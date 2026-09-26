import { defaultRoutingPolicy } from '@lumen/ai-providers';
import { SEED_RATE_CARDS } from '@lumen/billing-core';
import { describe, expect, it, vi } from 'vitest';
import { PostgresStore, seedDefaultCatalog } from './postgres.js';

describe('seedDefaultCatalog', () => {
  it('backfills every missing rate card even when plan revisions already exist', async () => {
    const statements: string[] = [];
    const pool = {
      query: async (statement: string) => {
        statements.push(statement);
        if (statement.includes('count(*)::int as n from pricing_plan_revision')) {
          return { rows: [{ n: 4 }] };
        }
        return { rows: [] };
      },
    };

    await seedDefaultCatalog(
      { ...pool, connect: async () => ({ query: pool.query, release() {} }) } as never,
      async () => {
        throw new Error('existing plans must not be seeded again');
      }
    );

    expect(
      statements.filter((statement) => statement.includes('insert into provider_rate_card'))
    ).toHaveLength(SEED_RATE_CARDS.length);
    const cardInserts = statements.filter((statement) =>
      statement.includes('insert into provider_rate_card')
    );
    expect(
      cardInserts.every((statement) => statement.includes('on conflict (id) do nothing'))
    ).toBe(true);
    expect(statements.some((statement) => statement.includes('pricing_plan ('))).toBe(false);
  });
});

describe('PostgresStore live-session vendor binding', () => {
  const userId = '8f970184-3d42-4c5d-8e1a-6c5c1526e175';

  it('returns the server-bound vendor on an atomic refresh', async () => {
    const query = vi.fn(async (statement: string) => {
      if (statement.includes('select vendor_id, generation_id from live_session')) {
        return {
          rowCount: 1,
          rows: [
            {
              vendor_id: 'speechmatics',
              generation_id: '6ef32ef7-6343-4ed4-a9c8-17c0553106c4',
            },
          ],
        };
      }
      return { rowCount: 1, rows: [] };
    });
    const release = vi.fn();
    const pool = {
      connect: async () => ({ query, release }),
    };
    const store = new PostgresStore(pool as never);

    await expect(store.tryOpenSession(userId, 'session-a', 1)).resolves.toEqual({
      state: 'refreshed',
      generation: '6ef32ef7-6343-4ed4-a9c8-17c0553106c4',
      vendor: 'speechmatics',
    });
    expect(release).toHaveBeenCalledTimes(1);
  });

  it('uses a first-write-wins update and returns the durable vendor', async () => {
    const query = vi.fn(async () => ({
      rows: [{ vendor_id: 'speechmatics' }],
    }));
    const store = new PostgresStore({ query } as never);

    await expect(
      store.finalizeSessionGrant(
        userId,
        'session-a',
        '6ef32ef7-6343-4ed4-a9c8-17c0553106c4',
        'soniox'
      )
    ).resolves.toBe('speechmatics');
    expect(query).toHaveBeenCalledWith(expect.stringContaining('coalesce(vendor_id, $4)'), [
      userId,
      'session-a',
      '6ef32ef7-6343-4ed4-a9c8-17c0553106c4',
      'soniox',
      120,
    ]);
    expect(query).toHaveBeenCalledWith(
      expect.stringContaining('coalesce(last_seen_at, opened_at) >='),
      expect.any(Array)
    );
    expect(query).toHaveBeenCalledWith(
      expect.stringContaining('last_seen_at = now()'),
      expect.any(Array)
    );
  });
});

describe('PostgresStore routing-policy CAS', () => {
  const policy = (version: number) => ({ ...defaultRoutingPolicy(1_800_000_000_000), version });
  const audit = {
    actorUserId: null,
    action: 'routing_policy.update' as const,
    target: 'v4',
    detail: { fromVersion: 3, toVersion: 4 },
  };

  it('locks the singleton, conditionally updates, audits, and commits in one transaction', async () => {
    const statements: string[] = [];
    const query = vi.fn(async (statement: string) => {
      statements.push(statement);
      if (statement.includes('select routing_policy_version')) {
        return { rowCount: 1, rows: [{ routing_policy_version: '3' }] };
      }
      if (statement.includes('returning routing_policy_version')) {
        return { rowCount: 1, rows: [{ routing_policy_version: '4' }] };
      }
      return { rowCount: 1, rows: [] };
    });
    const release = vi.fn();
    const connect = vi.fn(async () => ({ query, release }));
    const store = new PostgresStore({ connect } as never);

    await expect(
      store.applyRoutingPolicy({
        expectedRevision: 3,
        policy: policy(4),
        audit,
      })
    ).resolves.toEqual({ status: 'applied', revision: 4 });

    expect(statements.map((statement) => statement.trim().split(/\s+/)[0])).toEqual([
      'begin',
      'select',
      'update',
      'insert',
      'commit',
    ]);
    expect(statements[1]).toContain('for update');
    expect(statements[2]).toContain('where id = 1 and routing_policy_version = $3');
    expect(statements[3]).toContain('insert into audit_log');
    expect(release).toHaveBeenCalledTimes(1);
  });

  it('returns the locked current revision and never writes or audits a stale request', async () => {
    const statements: string[] = [];
    const query = vi.fn(async (statement: string) => {
      statements.push(statement);
      if (statement.includes('select routing_policy_version')) {
        return { rowCount: 1, rows: [{ routing_policy_version: '4' }] };
      }
      return { rowCount: 1, rows: [] };
    });
    const release = vi.fn();
    const store = new PostgresStore({
      connect: async () => ({ query, release }),
    } as never);

    await expect(
      store.applyRoutingPolicy({
        expectedRevision: 3,
        policy: policy(4),
        audit,
      })
    ).resolves.toEqual({ status: 'conflict', currentRevision: 4 });

    expect(statements.map((statement) => statement.trim().split(/\s+/)[0])).toEqual([
      'begin',
      'select',
      'rollback',
    ]);
    expect(statements.some((statement) => statement.includes('update app_config'))).toBe(false);
    expect(statements.some((statement) => statement.includes('insert into audit_log'))).toBe(false);
    expect(release).toHaveBeenCalledTimes(1);
  });

  it('rolls the policy update back when the audit insert fails', async () => {
    const statements: string[] = [];
    const query = vi.fn(async (statement: string) => {
      statements.push(statement);
      if (statement.includes('select routing_policy_version')) {
        return { rowCount: 1, rows: [{ routing_policy_version: '3' }] };
      }
      if (statement.includes('update app_config')) {
        return { rowCount: 1, rows: [{ routing_policy_version: '4' }] };
      }
      if (statement.includes('insert into audit_log')) {
        throw new Error('audit unavailable');
      }
      return { rowCount: 1, rows: [] };
    });
    const release = vi.fn();
    const store = new PostgresStore({
      connect: async () => ({ query, release }),
    } as never);

    await expect(
      store.applyRoutingPolicy({
        expectedRevision: 3,
        policy: policy(4),
        audit,
      })
    ).rejects.toThrow('audit unavailable');

    expect(statements.some((statement) => statement.trim() === 'commit')).toBe(false);
    expect(statements.at(-1)?.trim()).toBe('rollback');
    expect(release).toHaveBeenCalledTimes(1);
  });

  it('rejects version jumps before opening a database transaction', async () => {
    const connect = vi.fn();
    const store = new PostgresStore({ connect } as never);

    await expect(
      store.applyRoutingPolicy({
        expectedRevision: 3,
        policy: policy(5),
        audit,
      })
    ).rejects.toThrow('routing policy version must advance exactly once');
    expect(connect).not.toHaveBeenCalled();
  });

  it('initializes only while routing JSON is null and reads raw JSON with its revision', async () => {
    const initial = policy(0);
    const query = vi
      .fn()
      .mockResolvedValueOnce({ rowCount: 1, rows: [{ routing_policy_version: '0' }] })
      .mockResolvedValueOnce({
        rowCount: 1,
        rows: [{ routing_policy: { malformed: true }, routing_policy_version: '7' }],
      });
    const store = new PostgresStore({ query } as never);

    await expect(store.initializeRoutingPolicy(initial)).resolves.toBe(true);
    expect(query.mock.calls[0]?.[0]).toContain('where app_config.routing_policy is null');
    await expect(store.getRoutingPolicySnapshot()).resolves.toEqual({
      revision: 7,
      policy: { malformed: true },
    });
  });

  it('backfills a legacy embedded revision only inside first-column installation', async () => {
    const statements: string[] = [];
    const store = new PostgresStore({
      query: async (statement: string) => {
        statements.push(statement);
        return { rowCount: 0, rows: [] };
      },
    } as never);

    await (
      store as unknown as {
        ensureSchemaPatches(): Promise<void>;
      }
    ).ensureSchemaPatches();

    const bootstrap = statements.find(
      (statement) =>
        statement.includes("column_name = 'routing_policy_version'") &&
        statement.includes('update public.app_config')
    );
    expect(bootstrap).toContain('if not exists');
    expect(bootstrap).toContain('pg_advisory_xact_lock');
    expect(bootstrap).toContain('add column routing_policy_version');
    expect(
      statements.find(
        (statement) =>
          statement.includes('app_config_routing_policy_version_range') &&
          statement.includes('pg_constraint')
      )
    ).toContain('pg_advisory_xact_lock');
    expect(
      statements.filter(
        (statement) =>
          statement.includes('set routing_policy_version = case') &&
          !statement.includes("column_name = 'routing_policy_version'")
      )
    ).toEqual([]);
  });
});
