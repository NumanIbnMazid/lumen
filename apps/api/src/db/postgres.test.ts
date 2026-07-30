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

    await seedDefaultCatalog(pool, async () => {
      throw new Error('existing plans must not be seeded again');
    });

    expect(statements.filter((statement) => statement.includes('provider_rate_card'))).toHaveLength(
      SEED_RATE_CARDS.length
    );
    const cardInserts = statements.filter((statement) => statement.includes('provider_rate_card'));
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
