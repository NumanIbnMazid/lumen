import { randomUUID } from 'node:crypto';
import { defaultRoutingPolicy } from '@lumen/ai-providers';
import type { VendorRoutingPolicy } from '@lumen/shared-contracts';
import pg from 'pg';
import { afterAll, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { PostgresStore } from './postgres.js';

const { Pool } = pg;
const databaseUrl = process.env.LUMEN_TEST_DATABASE_URL;
const appDatabaseUrls = [process.env.DATABASE_URL, process.env.LUMEN_DATABASE_URL].filter(Boolean);
const explicitlyEnabled =
  process.env.LUMEN_RUN_POSTGRES_INTEGRATION === '1' &&
  Boolean(databaseUrl) &&
  !appDatabaseUrls.includes(databaseUrl);
const runId = randomUUID().replaceAll('-', '');
const schema = `lumen_routing_policy_test_${runId}`;

function policyAtVersion(
  version: number,
  primaryVendorId: 'speechmatics' | 'assemblyai' | 'soniox'
): VendorRoutingPolicy {
  const base = defaultRoutingPolicy(1_800_000_000_000 + version);
  return {
    ...base,
    version,
    routes: base.routes.map((route) =>
      route.capability === 'stt.batch'
        ? {
            ...route,
            primaryVendorId,
            fallbackVendorIds:
              primaryVendorId === 'speechmatics' ? ['assemblyai'] : ['speechmatics'],
          }
        : route
    ),
  };
}

function audit(target: string) {
  return {
    actorUserId: null,
    action: 'routing_policy.update' as const,
    target,
    detail: { target },
  };
}

describe.skipIf(!explicitlyEnabled)('PostgresStore routing-policy CAS integration', () => {
  const adminPool = new Pool({ connectionString: databaseUrl });
  const isolatedPool = new Pool({
    connectionString: databaseUrl,
    options: `-c search_path=${schema}`,
  });

  beforeAll(async () => {
    await adminPool.query(`create schema "${schema}"`);
    await adminPool.query(`
      create table "${schema}".app_config (
        id smallint primary key default 1 check (id = 1),
        routing_policy jsonb,
        routing_policy_version bigint not null default 0,
        updated_at timestamptz not null default now()
      )
    `);
    await adminPool.query(`
      create table "${schema}".audit_log (
        id bigint generated always as identity primary key,
        actor_user_id uuid,
        action text not null,
        target text,
        detail jsonb,
        created_at timestamptz not null default now()
      )
    `);
  });

  beforeEach(async () => {
    await isolatedPool.query('truncate table audit_log, app_config restart identity');
  });

  afterAll(async () => {
    await isolatedPool.end();
    await adminPool.query(`drop schema if exists "${schema}" cascade`);
    await adminPool.end();
  });

  it('allows exactly one writer from a shared revision and audits only the winner', async () => {
    const store = new PostgresStore(isolatedPool);
    expect(await store.initializeRoutingPolicy(policyAtVersion(0, 'speechmatics'))).toBe(true);

    const [first, second] = await Promise.all([
      store.applyRoutingPolicy({
        expectedRevision: 0,
        policy: policyAtVersion(1, 'assemblyai'),
        audit: audit('assemblyai'),
      }),
      store.applyRoutingPolicy({
        expectedRevision: 0,
        policy: policyAtVersion(1, 'soniox'),
        audit: audit('soniox'),
      }),
    ]);

    expect([first.status, second.status].sort()).toEqual(['applied', 'conflict']);
    const winningTarget = first.status === 'applied' ? 'assemblyai' : 'soniox';
    const snapshot = await store.getRoutingPolicySnapshot();
    const stored = snapshot.policy as VendorRoutingPolicy;
    expect(snapshot.revision).toBe(1);
    expect(stored.routes.find((route) => route.capability === 'stt.batch')?.primaryVendorId).toBe(
      winningTarget
    );
    const { rows } = await isolatedPool.query(
      'select action, target, detail from audit_log order by id'
    );
    expect(rows).toEqual([
      {
        action: 'routing_policy.update',
        target: winningTarget,
        detail: { target: winningTarget },
      },
    ]);
  });

  it('preserves stored JSONB text and audit count on a stale write', async () => {
    const store = new PostgresStore(isolatedPool);
    await store.initializeRoutingPolicy(policyAtVersion(0, 'speechmatics'));
    await store.applyRoutingPolicy({
      expectedRevision: 0,
      policy: policyAtVersion(1, 'assemblyai'),
      audit: audit('v1'),
    });
    const before = await isolatedPool.query(
      'select routing_policy::text as policy, routing_policy_version from app_config where id = 1'
    );
    const beforeAudit = await isolatedPool.query('select count(*)::int as n from audit_log');

    await expect(
      store.applyRoutingPolicy({
        expectedRevision: 0,
        policy: policyAtVersion(1, 'soniox'),
        audit: audit('stale'),
      })
    ).resolves.toEqual({ status: 'conflict', currentRevision: 1 });

    const after = await isolatedPool.query(
      'select routing_policy::text as policy, routing_policy_version from app_config where id = 1'
    );
    const afterAudit = await isolatedPool.query('select count(*)::int as n from audit_log');
    expect(after.rows).toEqual(before.rows);
    expect(afterAudit.rows).toEqual(beforeAudit.rows);
  });

  it('rolls back the real policy update when audit serialization fails', async () => {
    const store = new PostgresStore(isolatedPool);
    await store.initializeRoutingPolicy(policyAtVersion(0, 'speechmatics'));
    const circularDetail: Record<string, unknown> = {};
    circularDetail.self = circularDetail;

    await expect(
      store.applyRoutingPolicy({
        expectedRevision: 0,
        policy: policyAtVersion(1, 'assemblyai'),
        audit: {
          actorUserId: null,
          action: 'routing_policy.repair',
          target: 'v1',
          detail: circularDetail,
        },
      })
    ).rejects.toThrow();

    await expect(store.getRoutingPolicySnapshot()).resolves.toEqual({
      revision: 0,
      policy: policyAtVersion(0, 'speechmatics'),
    });
    const { rows } = await isolatedPool.query('select count(*)::int as n from audit_log');
    expect(rows[0]?.n).toBe(0);
  });

  it('installs the boot default once under concurrent initialization', async () => {
    const first = new PostgresStore(isolatedPool);
    const second = new PostgresStore(isolatedPool);

    const results = await Promise.all([
      first.initializeRoutingPolicy(policyAtVersion(0, 'speechmatics')),
      second.initializeRoutingPolicy(policyAtVersion(0, 'assemblyai')),
    ]);

    expect(results.sort()).toEqual([false, true]);
    const snapshot = await first.getRoutingPolicySnapshot();
    expect(snapshot.revision).toBe(0);
    expect(
      (snapshot.policy as VendorRoutingPolicy).routes.find(
        (route) => route.capability === 'stt.batch'
      )?.primaryVendorId
    ).toMatch(/^(speechmatics|assemblyai)$/);
  });
});
