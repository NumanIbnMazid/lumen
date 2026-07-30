import { describe, expect, it } from 'vitest';
import { InMemoryStore } from '../db/memory.js';
import { ensureDefaultRoutingPolicy } from './seed-routing-policy.js';

const NOW = 1_760_000_000_000;

describe('ensureDefaultRoutingPolicy', () => {
  it('persists the default policy when the store has none', async () => {
    const store = new InMemoryStore();
    expect((await store.getRoutingPolicySnapshot()).policy).toBeNull();

    const seeded = await ensureDefaultRoutingPolicy(store, NOW);

    expect(seeded).toBe(true);
    const stored = await store.getRoutingPolicySnapshot();
    expect(stored.policy).toMatchObject({ version: 0 });
    const policy = stored.policy as { routes: Array<{ capability: string }> };
    expect(policy.routes.length).toBeGreaterThan(0);
    expect(policy.routes.some((r) => r.capability === 'stt.batch')).toBe(true);
  });

  it('is idempotent and never overwrites an existing policy', async () => {
    const store = new InMemoryStore();
    const custom = {
      version: 99,
      updatedAt: NOW,
      routes: [
        {
          capability: 'stt.batch' as const,
          primaryVendorId: 'assemblyai',
          fallbackVendorIds: [],
          selectors: [],
          failoverAfterConsecutiveErrors: 3,
          enabled: true,
        },
      ],
    };
    await store.initializeRoutingPolicy(custom);

    const seeded = await ensureDefaultRoutingPolicy(store, NOW);

    expect(seeded).toBe(false);
    const stored = await store.getRoutingPolicySnapshot();
    expect(stored.policy).toMatchObject({ version: 99 });
  });
});
