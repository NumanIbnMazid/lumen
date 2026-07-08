import { describe, expect, it } from 'vitest';
import { InMemoryStore } from '../db/memory.js';
import { buildEntitlement } from './entitlements.js';

const NOW = 1_700_000_000_000;
const TTL = 7 * 86_400_000;

describe('buildEntitlement', () => {
  it('defaults byokEnabled to false and reflects the admin grant', async () => {
    const store = new InMemoryStore();
    await store.upsertAppUser({
      id: 'user_byok',
      email: 'byok@example.com',
      status: 'active',
      createdAt: NOW,
      byokEnabled: false,
    });
    expect((await buildEntitlement(store, 'user_byok', NOW, TTL)).byokEnabled).toBe(false);

    await store.setAppUserByokEnabled('user_byok', true);
    expect((await buildEntitlement(store, 'user_byok', NOW, TTL)).byokEnabled).toBe(true);
  });

  it('uses a trial grant when the only subscription is canceled', async () => {
    const store = new InMemoryStore();
    store.seedSubscription({
      id: 'sub_old',
      userId: 'user_1',
      orgId: null,
      paddleSubscriptionId: 'pad_old',
      paddleCustomerId: null,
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

  it('includes admin bonus grants in included allowance', async () => {
    const store = new InMemoryStore();
    store.seedSubscription({
      id: 'sub_1',
      userId: 'user_bonus',
      orgId: null,
      paddleSubscriptionId: 'pad_1',
      paddleCustomerId: 'ctm_1',
      status: 'active',
      planRevisionId: 'rev_pro_1',
      currentPeriodEnd: NOW + 30 * 86_400_000,
      createdAt: NOW,
      canceledAt: null,
    });
    await store.recordUsageAdjustment({
      userId: 'user_bonus',
      periodStart: 0,
      periodEnd: Number.MAX_SAFE_INTEGER,
      direction: 'bonus',
      minutes: 50,
      aiCredits: 10,
      actorUserId: 'admin_1',
    });

    const snap = await buildEntitlement(store, 'user_bonus', NOW, TTL);
    expect(snap.includedMinutes).toBe(1250);
    expect(snap.aiCredits).toBe(6010);
  });
});
