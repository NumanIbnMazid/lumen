import { describe, expect, it } from 'vitest';
import { InMemoryStore } from '../db/memory.js';
import {
  PlanRevisionUpdateError,
  createPlanRevisionFromBase,
  updatePlanRevision,
} from './admin-plans.js';

describe('updatePlanRevision', () => {
  it('allows pricing edits when no subscribers are pinned', async () => {
    const store = new InMemoryStore();
    const result = await updatePlanRevision(store, 'rev_starter_1', { priceUsd: 14 });
    expect(result.revision.priceUsd).toBe(14);
  });

  it('always allows paddle price id updates', async () => {
    const store = new InMemoryStore();
    await store.seedSubscription({
      id: 'sub_1',
      userId: 'u1',
      orgId: null,
      paddleSubscriptionId: 'pad_1',
      paddleCustomerId: null,
      status: 'active',
      planRevisionId: 'rev_pro_1',
      currentPeriodEnd: Date.now() + 86_400_000,
      createdAt: Date.now(),
      canceledAt: null,
    });
    const result = await updatePlanRevision(store, 'rev_pro_1', {
      paddlePriceId: 'pri_live_pro',
    });
    expect(result.revision.paddlePriceId).toBe('pri_live_pro');
    expect(result.subscriberCount).toBe(1);
  });

  it('blocks pricing edits when subscribers are pinned', async () => {
    const store = new InMemoryStore();
    await store.seedSubscription({
      id: 'sub_1',
      userId: 'u1',
      orgId: null,
      paddleSubscriptionId: 'pad_1',
      paddleCustomerId: null,
      status: 'active',
      planRevisionId: 'rev_pro_1',
      currentPeriodEnd: Date.now() + 86_400_000,
      createdAt: Date.now(),
      canceledAt: null,
    });
    await expect(updatePlanRevision(store, 'rev_pro_1', { priceUsd: 99 })).rejects.toMatchObject({
      code: 'pricing_locked',
    });
  });

  it('clears paddle price id on fork', async () => {
    const store = new InMemoryStore();
    await updatePlanRevision(store, 'rev_starter_1', { paddlePriceId: 'pri_old' });
    const fork = await createPlanRevisionFromBase(store, { baseRevisionId: 'rev_starter_1' });
    expect(fork.paddlePriceId).toBeNull();
  });

  it('forks into a new product slug when requested', async () => {
    const store = new InMemoryStore();
    const fork = await createPlanRevisionFromBase(store, {
      baseRevisionId: 'rev_starter_1',
      planSlug: 'starter-plus',
      displayName: 'Starter Plus',
    });
    expect(fork.planSlug).toBe('starter-plus');
    expect(fork.version).toBe(1);
    expect(fork.id).toBe('rev_starter-plus_1');
  });

  it('updates technical profile on fork', async () => {
    const store = new InMemoryStore();
    const fork = await createPlanRevisionFromBase(store, {
      baseRevisionId: 'rev_starter_1',
      technical: { liveAccuracy: { value: 'enhanced', locked: true } },
    });
    expect(fork.technical.liveAccuracy.value).toBe('enhanced');
    expect(fork.technical.liveAccuracy.locked).toBe(true);
  });

  it('updates technical profile in place', async () => {
    const store = new InMemoryStore();
    const result = await updatePlanRevision(store, 'rev_starter_1', {
      technical: { recapModel: 'gpt-4o-mini', chatModel: 'gpt-4o-mini' },
    });
    expect(result.revision.technical.recapModel).toBe('gpt-4o-mini');
    expect(result.revision.technical.chatModel).toBe('gpt-4o-mini');
  });

  it('throws not_found for unknown revision', async () => {
    const store = new InMemoryStore();
    await expect(
      updatePlanRevision(store, 'rev_missing', { isPublic: false })
    ).rejects.toBeInstanceOf(PlanRevisionUpdateError);
  });
});
