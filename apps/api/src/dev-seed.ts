import type { Subscription, TrialGrant } from '@lumen/shared-contracts';

const NOW = Date.now();

export function seedDevDashboardUsers(store: {
  seedSubscription: (sub: Subscription) => void;
  seedTrial: (trial: TrialGrant) => void;
  recordUsageEvents: (
    userId: string,
    events: readonly import('@lumen/shared-contracts').UsageEvent[]
  ) => Promise<unknown>;
}): void {
  store.seedSubscription({
    id: 'sub_pro_user',
    userId: 'pro_user',
    orgId: null,
    paddleSubscriptionId: 'pad_dev_pro',
    status: 'active',
    planRevisionId: 'rev_pro_1',
    currentPeriodEnd: NOW + 30 * 86_400_000,
    createdAt: NOW - 14 * 86_400_000,
    canceledAt: null,
  });
  store.seedTrial({
    id: 'trial_free_user',
    userId: 'free_user',
    minutes: 60,
    aiCredits: 200,
    deviceFingerprint: 'dev_fingerprint',
    claimedAt: NOW - 3 * 86_400_000,
  });
  store
    .recordUsageEvents('pro_user', [
      {
        clientEventId: '550e8400-e29b-41d4-a716-446655440001',
        userId: 'pro_user',
        kind: 'stt.stream.tick',
        meetingId: 'meet_demo',
        billableSeconds: 5400,
        estCostUsd: 0.084,
        createdAt: NOW - 86_400_000,
      },
      {
        clientEventId: '550e8400-e29b-41d4-a716-446655440002',
        userId: 'pro_user',
        kind: 'recap.complete',
        meetingId: 'meet_demo',
        inTokens: 1200,
        outTokens: 400,
        estCostUsd: 0.008,
        createdAt: NOW - 86_400_000,
      },
    ])
    .catch(() => {});
  store
    .recordUsageEvents('free_user', [
      {
        clientEventId: '550e8400-e29b-41d4-a716-446655440003',
        userId: 'free_user',
        kind: 'stt.stream.tick',
        meetingId: 'meet_trial',
        billableSeconds: 1800,
        estCostUsd: 0.012,
        createdAt: NOW - 2 * 86_400_000,
      },
    ])
    .catch(() => {});
}
