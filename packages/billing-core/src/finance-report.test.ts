import { describe, expect, it } from 'vitest';
import { buildRevenueReport, computeMrrUsd } from './finance-report.js';

const NOW = 1_700_000_000_000;
const FROM = NOW - 30 * 86_400_000;
const TO = NOW + 86_400_000;

describe('buildRevenueReport', () => {
  it('aggregates completed transactions and refunds', () => {
    const report = buildRevenueReport({
      fromMs: FROM,
      toMs: TO,
      transactions: [
        {
          id: 'tx1',
          paddleTransactionId: 'txn_1',
          userId: 'u1',
          paddleCustomerId: 'ctm_1',
          paddleSubscriptionId: 'sub_1',
          kind: 'subscription_payment',
          status: 'completed',
          planRevisionId: 'rev_pro_1',
          planSlug: 'pro',
          planDisplayName: 'Pro',
          billingInterval: 'month',
          grossAmountUsd: 29,
          feeAmountUsd: 1.95,
          netAmountUsd: 27.05,
          discountUsd: 0,
          currency: 'USD',
          paymentGateway: 'paddle',
          paymentMethodType: 'card',
          description: 'Pro monthly',
          paddleEventId: 'evt_1',
          occurredAt: NOW - 86_400_000,
          createdAt: NOW - 86_400_000,
        },
        {
          id: 'tx2',
          paddleTransactionId: 'txn_2',
          userId: 'u1',
          paddleCustomerId: 'ctm_1',
          paddleSubscriptionId: 'sub_1',
          kind: 'refund',
          status: 'refunded',
          planRevisionId: 'rev_pro_1',
          planSlug: 'pro',
          planDisplayName: 'Pro',
          billingInterval: 'month',
          grossAmountUsd: -5,
          feeAmountUsd: 0,
          netAmountUsd: -5,
          discountUsd: 0,
          currency: 'USD',
          paymentGateway: 'paddle',
          paymentMethodType: null,
          description: 'Partial refund',
          paddleEventId: 'evt_2',
          occurredAt: NOW - 43_200_000,
          createdAt: NOW - 43_200_000,
        },
      ],
      subscriptions: [],
      trials: [],
      usageAdjustments: [],
      planByRevisionId: new Map([
        ['rev_pro_1', { slug: 'pro', displayName: 'Pro', priceUsd: 29, billingInterval: 'month' }],
      ]),
    });
    expect(report.grossRevenueUsd).toBe(29);
    expect(report.netRevenueUsd).toBe(27.05);
    expect(report.refundsUsd).toBe(5);
    expect(report.completedCount).toBe(1);
    expect(report.refundedCount).toBe(1);
    expect(report.byPlan[0]?.planSlug).toBe('pro');
  });

  it('includes usage support adjustments in period', () => {
    const report = buildRevenueReport({
      fromMs: FROM,
      toMs: TO,
      transactions: [],
      subscriptions: [],
      trials: [
        {
          id: 't1',
          userId: 'u1',
          minutes: 60,
          aiCredits: 200,
          deviceFingerprint: 'fp',
          claimedAt: NOW,
        },
      ],
      usageAdjustments: [
        {
          id: 'adj1',
          userId: 'u1',
          periodStart: FROM,
          periodEnd: TO,
          direction: 'bonus',
          minutes: 100,
          aiCredits: 50,
          actorUserId: 'admin',
          createdAt: NOW - 1000,
        },
      ],
      planByRevisionId: new Map(),
    });
    expect(report.trialGrantsInPeriod).toBe(1);
    expect(report.usageSupport.bonusMinutesGranted).toBe(100);
    expect(report.usageSupport.bonusAiCreditsGranted).toBe(50);
  });
});

describe('computeMrrUsd', () => {
  it('sums monthly plan prices for active subs', () => {
    const mrr = computeMrrUsd(
      [
        {
          id: 'sub_1',
          userId: 'u1',
          orgId: null,
          paddleSubscriptionId: 'pad_1',
          paddleCustomerId: 'ctm_1',
          status: 'active',
          planRevisionId: 'rev_pro_1',
          currentPeriodEnd: NOW + 30 * 86_400_000,
          createdAt: NOW - 86_400_000,
          canceledAt: null,
        },
      ],
      new Map([
        ['rev_pro_1', { slug: 'pro', displayName: 'Pro', priceUsd: 29, billingInterval: 'month' }],
      ]),
      NOW
    );
    expect(mrr).toBe(29);
  });
});
