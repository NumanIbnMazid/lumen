import type { AccuracyMode, PlanRevision, ProviderRateCard } from '@lumen/shared-contracts';
import { sttCostUsd } from './cogs.js';
import { AI_CREDIT_USD } from './credits.js';
import { type MarginResult, type PaymentFee, computeMargin } from './margin.js';

/**
 * Provider price-drift detection and margin-impact analysis. There is no
 * official pricing API for our vendors, so drift is detected by comparing a
 * stored {@link ProviderRateCard} against an observed rate (from invoices /
 * usage APIs / a best-effort pricing-page monitor). Detection is informational;
 * an admin must approve any plan-revision change.
 */

export interface DriftInput {
  card: ProviderRateCard;
  observedUnitCostUsd: number;
  /** Minimum absolute fractional change to raise an alert (default 5%). */
  thresholdFraction?: number;
}

export interface DetectedDrift {
  provider: ProviderRateCard['provider'];
  sku: string;
  unit: ProviderRateCard['unit'];
  previousUnitCostUsd: number;
  observedUnitCostUsd: number;
  /** Signed fractional change: +0.10 means a 10% increase. */
  deltaFraction: number;
}

/** Returns drift details when the change exceeds threshold, else null. */
export function detectDrift(input: DriftInput): DetectedDrift | null {
  const threshold = input.thresholdFraction ?? 0.05;
  const prev = input.card.unitCostUsd;
  if (prev <= 0) return null;
  const delta = (input.observedUnitCostUsd - prev) / prev;
  if (Math.abs(delta) < threshold) return null;
  return {
    provider: input.card.provider,
    sku: input.card.sku,
    unit: input.card.unit,
    previousUnitCostUsd: prev,
    observedUnitCostUsd: input.observedUnitCostUsd,
    deltaFraction: delta,
  };
}

/** Lookup of vendor unit cost by (provider, sku). */
export type RateLookup = (provider: 'speechmatics' | 'assemblyai', sku: string) => number;

export function liveSkuForAccuracy(accuracy: AccuracyMode): string {
  return accuracy === 'enhanced' ? 'rt_enhanced' : 'rt_standard';
}

/**
 * Estimated variable COGS when a subscriber FULLY consumes a revision's
 * included minutes (at the plan's live accuracy) plus its entire AI-credit
 * budget. This is the conservative figure used for margin sanity checks.
 */
export function estimateRevisionCogsUsd(revision: PlanRevision, rates: RateLookup): number {
  const liveRate = rates('speechmatics', liveSkuForAccuracy(revision.technical.liveAccuracy.value));
  const sttUsd = sttCostUsd(revision.includedMinutes * 60, liveRate);
  const aiUsd = revision.aiCredits * AI_CREDIT_USD;
  return sttUsd + aiUsd;
}

export interface RevisionMarginImpact {
  before: MarginResult;
  after: MarginResult;
  /** after.grossMarginFraction - before.grossMarginFraction. */
  marginDeltaFraction: number;
}

/** Compare a revision's full-utilization margin under old vs new vendor rates. */
export function revisionMarginImpact(
  revision: PlanRevision,
  ratesBefore: RateLookup,
  ratesAfter: RateLookup,
  fee?: PaymentFee
): RevisionMarginImpact {
  const before = computeMargin({
    priceUsd: revision.priceUsd,
    cogsUsd: estimateRevisionCogsUsd(revision, ratesBefore),
    ...(fee ? { fee } : {}),
  });
  const after = computeMargin({
    priceUsd: revision.priceUsd,
    cogsUsd: estimateRevisionCogsUsd(revision, ratesAfter),
    ...(fee ? { fee } : {}),
  });
  return {
    before,
    after,
    marginDeltaFraction: after.grossMarginFraction - before.grossMarginFraction,
  };
}
