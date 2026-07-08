import type { PlanRevision, ProviderRateCard } from '@lumen/shared-contracts';
import { describe, expect, it } from 'vitest';
import { DEFAULT_PLAN_REVISIONS, SEED_RATE_CARDS, makeRateLookup } from './catalog.js';
import { previewMidSubscriptionImpact } from './mid-subscription.js';

function pro(): PlanRevision {
  const r = DEFAULT_PLAN_REVISIONS.find((x) => x.planSlug === 'pro');
  if (!r) throw new Error('no pro revision');
  return r;
}

const NOW = 1_783_000_000_000;
const DAY = 24 * 60 * 60 * 1000;

// A rate table where a hiked "after" makes live STT much more expensive.
function hiked(mult: number): ProviderRateCard[] {
  return SEED_RATE_CARDS.map((c) =>
    c.sku === 'rt_enhanced' ? { ...c, unitCostUsd: c.unitCostUsd * mult } : c
  );
}

describe('previewMidSubscriptionImpact', () => {
  it('splits cohorts and computes committed exposure over remaining term', () => {
    const p = previewMidSubscriptionImpact({
      revision: pro(),
      subscriptions: [
        { currentPeriodEndMs: NOW + 10 * DAY, billingInterval: 'month' },
        { currentPeriodEndMs: NOW + 300 * DAY, billingInterval: 'year' },
      ],
      ratesBefore: makeRateLookup(SEED_RATE_CARDS),
      ratesAfter: makeRateLookup(hiked(2)),
      nowMs: NOW,
      targetMarginFraction: 0.6,
      annualExposureBudgetUsd: 1_000_000,
    });
    expect(p.subscribers).toEqual({ total: 2, monthly: 1, annual: 1 });
    // Costlier vendor → positive committed exposure; annual dominates (300d vs 10d).
    expect(p.lockedExposureUsd).toBeGreaterThan(0);
    expect(p.lockedExposureAnnualUsd).toBeGreaterThan(0);
    expect(p.lockedExposureAnnualUsd).toBeGreaterThan(
      p.lockedExposureUsd - p.lockedExposureAnnualUsd
    );
    expect(p.runoffDateMs).toBe(NOW + 300 * DAY);
    expect(p.monthlyCogsAfterUsd).toBeGreaterThan(p.monthlyCogsBeforeUsd);
  });

  it('HARD BLOCKS when the locked-price cohort margin goes negative', () => {
    const p = previewMidSubscriptionImpact({
      revision: pro(),
      subscriptions: [{ currentPeriodEndMs: NOW + 30 * DAY, billingInterval: 'month' }],
      ratesBefore: makeRateLookup(SEED_RATE_CARDS),
      ratesAfter: makeRateLookup(hiked(50)), // absurd hike → negative gross profit
      nowMs: NOW,
      targetMarginFraction: 0.6,
      annualExposureBudgetUsd: 1_000_000,
    });
    expect(p.healthAfter).toBe('loss');
    expect(p.blocked).toBe(true);
    expect(p.blockReason).toMatch(/negative/i);
  });

  it('HARD BLOCKS when annual committed exposure exceeds the budget', () => {
    const p = previewMidSubscriptionImpact({
      revision: pro(),
      subscriptions: Array.from({ length: 500 }, () => ({
        currentPeriodEndMs: NOW + 360 * DAY,
        billingInterval: 'year' as const,
      })),
      ratesBefore: makeRateLookup(SEED_RATE_CARDS),
      ratesAfter: makeRateLookup(hiked(1.1)), // small hike: margin stays positive, but exposure adds up
      nowMs: NOW,
      targetMarginFraction: 0.6,
      annualExposureBudgetUsd: 10, // tiny budget
    });
    expect(p.healthAfter).not.toBe('loss'); // margin positive → not the negative-margin block
    expect(p.blocked).toBe(true);
    expect(p.blockReason).toMatch(/exposure/i);
  });

  it('requires a companion reprice when margin is thin (not blocked)', () => {
    const p = previewMidSubscriptionImpact({
      revision: pro(),
      subscriptions: [{ currentPeriodEndMs: NOW + 30 * DAY, billingInterval: 'month' }],
      ratesBefore: makeRateLookup(SEED_RATE_CARDS),
      ratesAfter: makeRateLookup(SEED_RATE_CARDS),
      nowMs: NOW,
      targetMarginFraction: 0.999, // impossible target → after-margin is below it but positive
      annualExposureBudgetUsd: 1_000_000,
    });
    expect(p.blocked).toBe(false);
    expect(p.requiresCompanionReprice).toBe(true);
    expect(p.newCohort.suggestedMinPriceUsd).toBeGreaterThan(0);
  });

  it('is a no-op economically when rates are unchanged', () => {
    const rates = makeRateLookup(SEED_RATE_CARDS);
    const p = previewMidSubscriptionImpact({
      revision: pro(),
      subscriptions: [{ currentPeriodEndMs: NOW + 30 * DAY, billingInterval: 'month' }],
      ratesBefore: rates,
      ratesAfter: rates,
      nowMs: NOW,
      targetMarginFraction: 0.3,
      annualExposureBudgetUsd: 1_000_000,
    });
    expect(p.lockedExposureUsd).toBe(0);
    expect(p.blocked).toBe(false);
  });
});
