import type { Subscription, TrialGrant } from '@lumen/shared-contracts';
import { describe, expect, it } from 'vitest';
import { resolveUsagePeriod, usageDeltasFromEvent } from './usage-rollup.js';

const NOW = 1_700_000_000_000;
const MONTH = 30 * 86_400_000;

describe('resolveUsagePeriod', () => {
  it('uses subscription billing period for active users', () => {
    const sub: Subscription = {
      id: 'sub_1',
      userId: 'u1',
      orgId: null,
      paddleSubscriptionId: 'pad',
      paddleCustomerId: 'ctm',
      status: 'active',
      planRevisionId: 'rev_starter_1',
      currentPeriodEnd: NOW + MONTH,
      createdAt: NOW + MONTH / 2,
      canceledAt: null,
    };
    const period = resolveUsagePeriod({ subscription: sub, trial: null, planRevision: null });
    expect(period.periodEnd).toBe(NOW + MONTH);
    expect(period.periodStart).toBe(NOW + MONTH / 2);
  });

  it('uses trial grant window when no subscription', () => {
    const trial: TrialGrant = {
      id: 't1',
      userId: 'u1',
      minutes: 60,
      aiCredits: 200,
      deviceFingerprint: 'fp',
      claimedAt: NOW,
    };
    const period = resolveUsagePeriod({ subscription: null, trial, planRevision: null });
    expect(period.periodStart).toBe(NOW);
    expect(period.periodEnd).toBe(NOW + MONTH);
  });
});

describe('usageDeltasFromEvent', () => {
  it('converts stream ticks to whole minutes', () => {
    expect(
      usageDeltasFromEvent({
        clientEventId: 'e1',
        userId: 'u1',
        kind: 'stt.stream.tick',
        meetingId: 'm1',
        billableSeconds: 600,
        estCostUsd: 0,
        createdAt: NOW,
      })
    ).toEqual({ minutes: 10, aiCredits: 0 });
  });

  it('converts LLM spend to credits', () => {
    const d = usageDeltasFromEvent({
      clientEventId: 'e2',
      userId: 'u1',
      kind: 'recap.complete',
      meetingId: 'm1',
      inTokens: 1000,
      outTokens: 500,
      estCostUsd: 0.008,
      createdAt: NOW,
    });
    expect(d.minutes).toBe(0);
    expect(d.aiCredits).toBe(8);
  });

  it('falls back to 1 credit when tokens exist but estCostUsd is zero', () => {
    const d = usageDeltasFromEvent({
      clientEventId: 'e3',
      userId: 'u1',
      kind: 'chat.complete',
      meetingId: 'm1',
      inTokens: 400,
      outTokens: 80,
      estCostUsd: 0,
      createdAt: NOW,
    });
    expect(d).toEqual({ minutes: 0, aiCredits: 1 });
  });

  it('counts any completed LLM event as at least 1 credit', () => {
    const d = usageDeltasFromEvent({
      clientEventId: 'e4',
      userId: 'u1',
      kind: 'chat.complete',
      meetingId: 'm1',
      estCostUsd: 0,
      createdAt: NOW,
    });
    expect(d).toEqual({ minutes: 0, aiCredits: 1 });
  });
});
