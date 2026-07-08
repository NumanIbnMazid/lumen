import type { PlanRevision } from '@lumen/shared-contracts';
import { type RateLookup, type VendorForCapability, estimateRevisionCogsUsd } from './drift.js';
import { type PaymentFee, computeMargin } from './margin.js';
import { suggestMinPriceForMargin } from './plan-studio.js';

/**
 * Mid-subscription vendor-cost economics (LUM-0061).
 *
 * A vendor swap changes COGS immediately for everyone, but existing subscribers
 * are pinned to their PlanRevision — their PRICE is locked until `currentPeriodEnd`.
 * So we absorb the COGS delta on that grandfathered cohort now (no repricing lever
 * until renewal), while new signups can be put on a repriced R+1. This computes
 * the two-cohort console model + the guardrail predicate the operator sees before
 * confirming a vendor change.
 */

export type BillingInterval = 'month' | 'year';

/** An active subscription pinned to the revision under change. */
export interface GrandfatheredSub {
  /** When this sub renews and can be moved to a repriced revision. */
  currentPeriodEndMs: number;
  billingInterval: BillingInterval;
}

export interface MidSubscriptionImpactInput {
  /** The locked revision R that existing subs are on. */
  revision: PlanRevision;
  /** Active subscriptions pinned to R. */
  subscriptions: readonly GrandfatheredSub[];
  ratesBefore: RateLookup;
  ratesAfter: RateLookup;
  /** Per-capability routed vendor before/after the change (defaults to speechmatics). */
  vendorForBefore?: VendorForCapability;
  vendorForAfter?: VendorForCapability;
  nowMs: number;
  fee?: PaymentFee;
  /** Target gross-margin fraction; below it the change needs a companion reprice. */
  targetMarginFraction: number;
  /** Hard-block threshold on the annual cohort's absolute committed loss. */
  annualExposureBudgetUsd: number;
}

export interface MidSubscriptionImpactPreview {
  lockedPriceUsd: number;
  subscribers: { total: number; monthly: number; annual: number };
  /** Per-full-utilization-month COGS at the old vs new routed vendor. */
  monthlyCogsBeforeUsd: number;
  monthlyCogsAfterUsd: number;
  marginBeforeFraction: number;
  marginAfterFraction: number;
  grossProfitAfterUsd: number;
  healthAfter: 'good' | 'thin' | 'loss';
  /**
   * Total committed COGS change across the grandfathered cohort from now until
   * each sub renews (positive = extra cost we're locked into; negative = savings).
   */
  lockedExposureUsd: number;
  /** The annual cohort's share — dominant because annual runs off up to ~12x longer. */
  lockedExposureAnnualUsd: number;
  /** When the last grandfathered sub renews (repricing fully catches up). */
  runoffDateMs: number | null;
  newCohort: { repriceable: true; suggestedMinPriceUsd: number };
  blocked: boolean;
  blockReason: string | null;
  /** Change is allowed but the operator must publish a repriced R+1 for new signups. */
  requiresCompanionReprice: boolean;
}

const MONTH_MS = 30.44 * 24 * 60 * 60 * 1000;

function health(grossProfitUsd: number, fraction: number): 'good' | 'thin' | 'loss' {
  if (grossProfitUsd < 0) return 'loss';
  if (fraction < 0.5) return 'thin';
  return 'good';
}

export function previewMidSubscriptionImpact(
  input: MidSubscriptionImpactInput
): MidSubscriptionImpactPreview {
  const { revision, subscriptions, nowMs, fee, targetMarginFraction, annualExposureBudgetUsd } =
    input;

  const monthlyCogsBeforeUsd = estimateRevisionCogsUsd(
    revision,
    input.ratesBefore,
    input.vendorForBefore
  );
  const monthlyCogsAfterUsd = estimateRevisionCogsUsd(
    revision,
    input.ratesAfter,
    input.vendorForAfter
  );
  const monthlyDelta = monthlyCogsAfterUsd - monthlyCogsBeforeUsd;

  const marginArgs = (cogsUsd: number) =>
    computeMargin({ priceUsd: revision.priceUsd, cogsUsd, ...(fee ? { fee } : {}) });
  const marginBefore = marginArgs(monthlyCogsBeforeUsd);
  const marginAfter = marginArgs(monthlyCogsAfterUsd);

  let monthly = 0;
  let annual = 0;
  let lockedExposureUsd = 0;
  let lockedExposureAnnualUsd = 0;
  let runoffDateMs: number | null = null;
  for (const sub of subscriptions) {
    if (sub.billingInterval === 'year') annual += 1;
    else monthly += 1;
    const remainingMs = Math.max(0, sub.currentPeriodEndMs - nowMs);
    const exposure = monthlyDelta * (remainingMs / MONTH_MS);
    lockedExposureUsd += exposure;
    if (sub.billingInterval === 'year') lockedExposureAnnualUsd += exposure;
    runoffDateMs = Math.max(runoffDateMs ?? 0, sub.currentPeriodEndMs) || null;
  }

  const suggestedMinPriceUsd = suggestMinPriceForMargin(
    monthlyCogsAfterUsd,
    targetMarginFraction,
    fee
  );

  // Guardrails on the GRANDFATHERED cohort (locked price, no repricing lever).
  let blocked = false;
  let blockReason: string | null = null;
  if (marginAfter.grossProfitUsd < 0) {
    blocked = true;
    blockReason = 'Grandfathered cohort gross profit goes negative at the locked price.';
  } else if (lockedExposureAnnualUsd > annualExposureBudgetUsd) {
    blocked = true;
    blockReason = `Annual committed exposure ($${lockedExposureAnnualUsd.toFixed(0)}) exceeds the budget ($${annualExposureBudgetUsd.toFixed(0)}).`;
  }
  const requiresCompanionReprice =
    !blocked && marginAfter.grossMarginFraction < targetMarginFraction;

  return {
    lockedPriceUsd: revision.priceUsd,
    subscribers: { total: subscriptions.length, monthly, annual },
    monthlyCogsBeforeUsd,
    monthlyCogsAfterUsd,
    marginBeforeFraction: marginBefore.grossMarginFraction,
    marginAfterFraction: marginAfter.grossMarginFraction,
    grossProfitAfterUsd: marginAfter.grossProfitUsd,
    healthAfter: health(marginAfter.grossProfitUsd, marginAfter.grossMarginFraction),
    lockedExposureUsd,
    lockedExposureAnnualUsd,
    runoffDateMs,
    newCohort: { repriceable: true, suggestedMinPriceUsd },
    blocked,
    blockReason,
    requiresCompanionReprice,
  };
}
