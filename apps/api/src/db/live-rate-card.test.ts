import { SEED_RATE_CARDS } from '@lumen/billing-core';
import { describe, expect, it, vi } from 'vitest';
import { InMemoryStore } from './memory.js';
import { PostgresStore, seedDefaultCatalog } from './postgres.js';

const card = {
  id: 'synthetic-card',
  provider: 'meta',
  sku: 'rt_standard',
  unit: 'hour',
  unitCostUsd: 0.72,
  source: 'synthetic',
  effectiveFrom: 1000,
  verifiedAt: 1000,
} as const;

const audit = {
  actorUserId: null,
  action: 'rate_card.create',
  target: card.id,
  detail: { source: 'synthetic' },
} as const;

describe('create-only live rate storage', () => {
  it('never overwrites a concurrently submitted live price in memory', async () => {
    const store = new InMemoryStore();
    expect(
      await Promise.all([
        store.createLiveRateCard(card, audit),
        store.createLiveRateCard({ ...card, id: 'other', unitCostUsd: 9 }, audit),
      ])
    ).toEqual([true, false]);
    expect((await store.listRateCards()).filter((row) => row.provider === 'meta')).toEqual([card]);
    expect(await store.listAuditLog()).toHaveLength(1);
  });
  it('keeps the rate and audit unchanged when memory preparation fails, then permits retry', async () => {
    const store = new InMemoryStore();
    const before = await store.listRateCards();
    const invalidAudit = { ...audit, detail: { invalid: () => {} } };
    await expect(store.createLiveRateCard(card, invalidAudit)).rejects.toThrow();
    expect(await store.listRateCards()).toEqual(before);
    expect(await store.listAuditLog()).toEqual([]);
    expect(await store.createLiveRateCard(card, audit)).toBe(true);
    expect(await store.listAuditLog()).toHaveLength(1);
  });
  it.each([false, true])(
    'locks before checking/inserting and releases after commit (existing=%s)',
    async (existing) => {
      const query = vi.fn(async (sql: string) => {
        if (sql.startsWith('select id')) return { rows: existing ? [{ id: 'existing' }] : [] };
        if (sql.includes('insert into')) return { rows: [{ id: card.id }] };
        return { rows: [] };
      });
      const release = vi.fn();
      const store = new PostgresStore({ connect: async () => ({ query, release }) } as never);
      expect(await store.createLiveRateCard(card, audit)).toBe(!existing);
      expect(query.mock.calls.map(([sql]) => sql)[0]).toBe('begin');
      expect(query.mock.calls[1]?.[0]).toContain('pg_advisory_xact_lock');
      expect(query.mock.calls[2]?.[0]).toContain('select id from provider_rate_card');
      expect(query.mock.calls.at(-1)?.[0]).toBe('commit');
      expect(query.mock.calls.some(([sql]) => sql.includes('insert into'))).toBe(!existing);
      expect(query).toHaveBeenCalledWith(expect.stringContaining('pg_advisory_xact_lock'), [
        'live_rate_card:["meta","rt_standard"]',
      ]);
      expect(release).toHaveBeenCalledOnce();
    }
  );
  it('does not activate a rate when its audit insert fails', async () => {
    const query = vi.fn(async (sql: string) => {
      if (sql.includes('insert into audit_log')) throw new Error('synthetic audit failure');
      if (sql.includes('insert into provider_rate_card')) return { rows: [{ id: card.id }] };
      return { rows: [] };
    });
    const release = vi.fn();
    const store = new PostgresStore({ connect: async () => ({ query, release }) } as never);
    await expect(
      store.createLiveRateCard(card, {
        actorUserId: null,
        action: 'rate_card.create',
        target: card.id,
        detail: {},
      })
    ).rejects.toThrow('synthetic audit failure');
    expect(query.mock.calls.at(-1)?.[0]).toBe('rollback');
    expect(query.mock.calls.some(([sql]) => sql === 'commit')).toBe(false);
    expect(release).toHaveBeenCalledOnce();
  });
  it('rolls back and releases the database connection on insertion failure', async () => {
    const query = vi.fn(async (sql: string) => {
      if (sql.includes('insert into')) throw new Error('synthetic insert failure');
      return { rows: [] };
    });
    const release = vi.fn();
    const store = new PostgresStore({ connect: async () => ({ query, release }) } as never);
    await expect(store.createLiveRateCard(card, audit)).rejects.toThrow('synthetic insert failure');
    expect(query.mock.calls.at(-1)?.[0]).toBe('rollback');
    expect(release).toHaveBeenCalledOnce();
  });
});

// Executes the emitted transaction statements with isolated pending writes and
// a shared advisory lock, including callers on distinct connection handles.
function catalogPool() {
  let committed: Array<{ id: string; provider: string; sku: string; price: number }> = [];
  let tail = Promise.resolve();
  const pool = {
    query: async () => ({ rows: [{ n: 1 }] }),
    connect: async () => {
      let pending: typeof committed = [];
      let unlock: (() => void) | undefined;
      return {
        release() {
          unlock?.();
          unlock = undefined;
        },
        async query(sql: string, values: unknown[] = []) {
          if (sql.includes('pg_advisory_xact_lock')) {
            const prior = tail;
            tail = new Promise<void>((resolve) => {
              unlock = resolve;
            });
            await prior;
          } else if (sql.startsWith('select id')) {
            return {
              rows: committed.filter((row) =>
                sql.includes('where id=')
                  ? row.id === values[0]
                  : row.provider === values[0] && row.sku === values[1]
              ),
            };
          } else if (sql.startsWith('insert into provider_rate_card')) {
            if (committed.some((row) => row.id === values[0])) return { rows: [] };
            pending.push({
              id: String(values[0]),
              provider: String(values[1]),
              sku: String(values[2]),
              price: Number(values[4]),
            });
            return { rows: [{ id: values[0] }] };
          } else if (sql === 'commit') {
            committed = [...committed, ...pending];
            pending = [];
            unlock?.();
            unlock = undefined;
          } else if (sql === 'rollback') {
            pending = [];
            unlock?.();
            unlock = undefined;
          }
          return { rows: [] };
        },
      };
    },
  };
  return { pool, cards: () => committed };
}

describe('operator rate preservation during startup', () => {
  const seed = SEED_RATE_CARDS.find(
    (row) => row.provider === 'speechmatics' && row.sku === 'rt_standard'
  );
  if (!seed) throw new Error('Expected seeded Speechmatics standard rate');
  it('retains every unit-specific default card on fresh and repeated startup', async () => {
    const { pool, cards } = catalogPool();
    await seedDefaultCatalog(pool as never, async () => {});
    await seedDefaultCatalog(pool as never, async () => {});
    expect(
      cards()
        .map((row) => row.id)
        .sort()
    ).toEqual(SEED_RATE_CARDS.map((row) => row.id).sort());
  });
  it('does not restore a deleted seed over a recreated operator rate on restart', async () => {
    const { pool, cards } = catalogPool();
    const store = new PostgresStore(pool as never);
    // The deleted seeded key is absent before the admin recreates it.
    const replacement = { ...seed, id: 'synthetic-replacement', unitCostUsd: 9 };
    expect(await store.createLiveRateCard(replacement, audit)).toBe(true);
    await seedDefaultCatalog(pool as never, async () => {});
    await seedDefaultCatalog(pool as never, async () => {});
    expect(cards().filter((row) => row.provider === seed.provider && row.sku === seed.sku)).toEqual(
      [{ id: replacement.id, provider: seed.provider, sku: seed.sku, price: 9 }]
    );
  });
  it('cannot insert competing prices when seed and administrator creation overlap', async () => {
    const { pool, cards } = catalogPool();
    const store = new PostgresStore(pool as never);
    await Promise.all([
      seedDefaultCatalog(pool as never, async () => {}),
      store.createLiveRateCard({ ...seed, id: 'synthetic-concurrent', unitCostUsd: 9 }, audit),
    ]);
    expect(
      cards().filter((row) => row.provider === seed.provider && row.sku === seed.sku)
    ).toHaveLength(1);
  });
});
