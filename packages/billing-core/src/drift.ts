import type {
  AccuracyMode,
  Capability,
  PlanRevision,
  ProviderRateCard,
  VendorId,
} from '@lumen/shared-contracts';
import { makeRateLookup } from './catalog.js';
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

/** Lookup of vendor unit cost by (vendorId, sku). `VendorId` is an open slug,
 *  so this now costs ANY routed vendor, not just the legacy speechmatics pair. */
export type RateLookup = (vendorId: VendorId, sku: string) => number;

/**
 * Resolves which vendor serves a capability for COGS costing. Supply one built
 * from the active `VendorRoutingPolicy` (via ai-providers `resolveVendorChain`)
 * so a revision is costed at the ACTUAL routed vendor's rate. Defaults to
 * `speechmatics` to preserve prior behavior when no policy is threaded through
 * (LUM-0061).
 */
export type VendorForCapability = (capability: Capability) => VendorId;
export const DEFAULT_VENDOR_FOR: VendorForCapability = () => 'speechmatics';

export function liveSkuForAccuracy(accuracy: AccuracyMode): string {
  return accuracy === 'enhanced' ? 'rt_enhanced' : 'rt_standard';
}

export function batchSkuForAccuracy(accuracy: AccuracyMode): string {
  return accuracy === 'enhanced' ? 'batch_enhanced' : 'batch_standard';
}

/**
 * Estimated variable COGS when a subscriber FULLY consumes a revision's
 * included minutes (at the plan's live accuracy, plus batch when enabled)
 * plus its entire AI-credit budget. `vendorFor` costs each capability at its
 * routed vendor; omit it to cost everything at Speechmatics (legacy behavior).
 */
export function estimateRevisionCogsUsd(
  revision: PlanRevision,
  rates: RateLookup,
  vendorFor: VendorForCapability = DEFAULT_VENDOR_FOR
): number {
  const liveVendor = vendorFor('stt.live');
  const liveRate = rates(liveVendor, liveSkuForAccuracy(revision.technical.liveAccuracy.value));
  let sttUsd = sttCostUsd(revision.includedMinutes * 60, liveRate);
  if (revision.technical.postMeetingBatchEnabled) {
    const batchVendor = vendorFor('stt.batch');
    const batchRate = rates(
      batchVendor,
      batchSkuForAccuracy(revision.technical.batchAccuracy.value)
    );
    sttUsd += sttCostUsd(revision.includedMinutes * 60, batchRate);
  }
  const aiUsd = revision.aiCredits * AI_CREDIT_USD;
  return sttUsd + aiUsd;
}

export interface RevisionMarginImpact {
  before: MarginResult;
  after: MarginResult;
  /** after.grossMarginFraction - before.grossMarginFraction. */
  marginDeltaFraction: number;
}

/** Compare margin when only the technical profile changes (price/allowances fixed). */
export function revisionTechnicalMarginDelta(
  revision: PlanRevision,
  technicalAfter: PlanRevision['technical'],
  rateCards: readonly ProviderRateCard[],
  fee?: PaymentFee
): RevisionMarginImpact {
  const rates = makeRateLookup(rateCards);
  const beforeRevision = revision;
  const afterRevision = { ...revision, technical: technicalAfter };
  const before = computeMargin({
    priceUsd: revision.priceUsd,
    cogsUsd: estimateRevisionCogsUsd(beforeRevision, rates),
    ...(fee ? { fee } : {}),
  });
  const after = computeMargin({
    priceUsd: revision.priceUsd,
    cogsUsd: estimateRevisionCogsUsd(afterRevision, rates),
    ...(fee ? { fee } : {}),
  });
  return {
    before,
    after,
    marginDeltaFraction: after.grossMarginFraction - before.grossMarginFraction,
  };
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
