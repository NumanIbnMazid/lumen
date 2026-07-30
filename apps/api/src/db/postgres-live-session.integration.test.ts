import { randomUUID } from 'node:crypto';
import pg from 'pg';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { PostgresStore } from './postgres.js';

const { Pool } = pg;
const databaseUrl = process.env.LUMEN_TEST_DATABASE_URL;
const appDatabaseUrls = [process.env.DATABASE_URL, process.env.LUMEN_DATABASE_URL].filter(Boolean);
const explicitlyEnabled =
  process.env.LUMEN_RUN_POSTGRES_INTEGRATION === '1' &&
  Boolean(databaseUrl) &&
  !appDatabaseUrls.includes(databaseUrl);
const runId = randomUUID().replaceAll('-', '');
const schema = `lumen_live_session_test_${runId}`;

describe.skipIf(!explicitlyEnabled)('PostgresStore live-session lifecycle integration', () => {
  const adminPool = new Pool({ connectionString: databaseUrl });
  const isolatedPool = new Pool({
    connectionString: databaseUrl,
    options: `-c search_path=${schema}`,
  });
  const userId = '8f970184-3d42-4c5d-8e1a-6c5c1526e175';
  const expiryUserId = '3618f55f-bbb0-4bdd-a7bb-d74fbe2eb44f';

  beforeAll(async () => {
    await adminPool.query(`create schema "${schema}"`);
    await adminPool.query(`
      create table "${schema}".live_session (
        user_id uuid not null,
        session_id text not null,
        opened_at timestamptz not null default now(),
        last_seen_at timestamptz,
        closed_at timestamptz,
        vendor_id text,
        generation_id uuid,
        primary key (user_id, session_id)
      )
    `);
  });

  afterAll(async () => {
    await isolatedPool.end();
    await adminPool.query(`drop schema if exists "${schema}" cascade`);
    await adminPool.end();
  });

  it('rejects stale finalization and cleanup after close/reopen under concurrent queries', async () => {
    const store = new PostgresStore(isolatedPool);
    const first = await store.tryOpenSession(userId, 'session-a', 1);
    if (!first || first.state !== 'opened') throw new Error('first reservation missing');
    await store.closeSession(userId, 'session-a');
    const second = await store.tryOpenSession(userId, 'session-a', 1);
    if (!second || second.state !== 'opened') throw new Error('second reservation missing');

    const [staleVendor, currentVendor] = await Promise.all([
      store.finalizeSessionGrant(userId, 'session-a', first.generation, 'speechmatics'),
      store.finalizeSessionGrant(userId, 'session-a', second.generation, 'soniox'),
    ]);
    expect(staleVendor).toBeNull();
    expect(currentVendor).toBe('soniox');

    await store.closeSessionGeneration(userId, 'session-a', first.generation);
    expect(await store.getActiveSessionCount(userId)).toBe(1);
    await expect(store.tryOpenSession(userId, 'session-a', 1)).resolves.toEqual({
      state: 'refreshed',
      generation: second.generation,
      vendor: 'soniox',
    });
  });

  it('rejects a refreshed finalization after close and after close/reopen', async () => {
    const store = new PostgresStore(isolatedPool);
    const first = await store.tryOpenSession(userId, 'session-b', 2);
    if (!first || first.state !== 'opened') throw new Error('first reservation missing');
    expect(
      await store.finalizeSessionGrant(userId, 'session-b', first.generation, 'speechmatics')
    ).toBe('speechmatics');
    const refreshed = await store.tryOpenSession(userId, 'session-b', 2);
    if (!refreshed || refreshed.state !== 'refreshed' || !refreshed.generation) {
      throw new Error('refresh reservation missing');
    }

    await store.closeSession(userId, 'session-b');
    expect(
      await store.finalizeSessionGrant(userId, 'session-b', refreshed.generation, 'speechmatics')
    ).toBeNull();

    const reopened = await store.tryOpenSession(userId, 'session-b', 2);
    if (!reopened || reopened.state !== 'opened') throw new Error('reopened reservation missing');
    expect(
      await store.finalizeSessionGrant(userId, 'session-b', refreshed.generation, 'speechmatics')
    ).toBeNull();
    expect(
      await store.finalizeSessionGrant(userId, 'session-b', reopened.generation, 'soniox')
    ).toBe('soniox');
  });

  it('rejects finalization after heartbeat expiry and allows a fresh slot', async () => {
    const store = new PostgresStore(isolatedPool);
    const stale = await store.tryOpenSession(expiryUserId, 'session-c-stale', 1);
    if (!stale || stale.state !== 'opened') throw new Error('stale reservation missing');
    await isolatedPool.query(
      `update live_session
       set last_seen_at = now() - interval '121 seconds'
       where user_id = $1 and session_id = $2`,
      [expiryUserId, 'session-c-stale']
    );

    expect(await store.getActiveSessionCount(expiryUserId)).toBe(0);
    expect(
      await store.finalizeSessionGrant(
        expiryUserId,
        'session-c-stale',
        stale.generation,
        'speechmatics'
      )
    ).toBeNull();

    const fresh = await store.tryOpenSession(expiryUserId, 'session-c-fresh', 1);
    if (!fresh || fresh.state !== 'opened') throw new Error('fresh reservation missing');
    expect(fresh.generation).not.toBe(stale.generation);
    expect(
      await store.finalizeSessionGrant(
        expiryUserId,
        'session-c-fresh',
        fresh.generation,
        'speechmatics'
      )
    ).toBe('speechmatics');
  });

  it('starts the heartbeat lease at successful finalization', async () => {
    const store = new PostgresStore(isolatedPool);
    const leaseUserId = '37024ab5-0a55-4791-b39f-6952cc2dd47f';
    const opened = await store.tryOpenSession(leaseUserId, 'session-d-slow-mint', 1);
    if (!opened || opened.state !== 'opened') throw new Error('reservation missing');
    await isolatedPool.query(
      `update live_session
       set opened_at = now() - interval '119 seconds',
           last_seen_at = now() - interval '119 seconds'
       where user_id = $1 and session_id = $2`,
      [leaseUserId, 'session-d-slow-mint']
    );

    expect(
      await store.finalizeSessionGrant(
        leaseUserId,
        'session-d-slow-mint',
        opened.generation,
        'speechmatics'
      )
    ).toBe('speechmatics');
    expect(await store.getActiveSessionCount(leaseUserId)).toBe(1);

    const { rows } = await isolatedPool.query(
      `select extract(epoch from (now() - last_seen_at))::double precision as age_seconds
       from live_session
       where user_id = $1 and session_id = $2`,
      [leaseUserId, 'session-d-slow-mint']
    );
    expect(Number(rows[0]?.age_seconds)).toBeLessThan(5);
  });
});
