import { describe, expect, it } from 'vitest';
import { InMemoryStore } from '../db/memory.js';
import { buildEntitlement } from './entitlements.js';

const NOW = 1_700_000_000_000;
const TTL = 7 * 86_400_000;

describe('buildEntitlement', () => {
  it('uses a trial grant when the only subscription is canceled', async () => {
    const store = new InMemoryStore();
    store.seedSubscription({
      id: 'sub_old',
      userId: 'user_1',
      orgId: null,
      paddleSubscriptionId: 'pad_old',
      status: 'canceled',
      planRevisionId: 'rev_pro_1',
      currentPeriodEnd: NOW - 86_400_000,
      createdAt: NOW - 60 * 86_400_000,
      canceledAt: NOW - 30 * 86_400_000,
    });
    store.seedTrial({
      id: 'trial_user_1',
      userId: 'user_1',
      minutes: 60,
      aiCredits: 200,
      deviceFingerprint: 'device_a',
      claimedAt: NOW - 86_400_000,
    });

    const snap = await buildEntitlement(store, 'user_1', NOW, TTL);

    expect(snap.status).toBe('trialing');
    expect(snap.planSlug).toBe('trial');
    expect(snap.minutesRemaining).toBe(60);
  });

  it('returns a locked snapshot when there is no active plan or trial', async () => {
    const store = new InMemoryStore();
    const snap = await buildEntitlement(store, 'new_user', NOW, TTL);
    expect(snap.planSlug).toBe('none');
    expect(snap.minutesRemaining).toBe(0);
    expect(snap.status).toBe('canceled');
  });
});
