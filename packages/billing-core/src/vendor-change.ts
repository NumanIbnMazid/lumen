import type {
  Capability,
  PlanRevision,
  ProviderRateCard,
  VendorChangeSideEffectPreview,
  VendorId,
} from '@lumen/shared-contracts';
import { PADDLE_FEE, type PaymentFee, computeMargin } from './margin.js';
import { estimateRevisionCogsAtUtilization } from './utilization-margin.js';

export interface VendorChangePreviewInput {
  capability: Capability;
  fromVendorId: VendorId | null;
  toVendorId: VendorId;
  /** SKUs the candidate route needs before it can receive production traffic. */
  requiredSkus: readonly string[];
  rateCards: readonly ProviderRateCard[];
  /** Affected paid plan revisions. Trial plans are ignored for margin flags. */
  revisions: readonly PlanRevision[];
  /** Target gross margin fraction, e.g. 0.65 = 65%. */
  targetGrossMarginFraction?: number;
  fee?: PaymentFee;
}

function hasRateCard(
  rateCards: readonly ProviderRateCard[],
  vendorId: VendorId,
  sku: string
): boolean {
  return rateCards.some((card) => card.provider === vendorId && card.sku === sku);
}

function grossMarginFor(
  revision: PlanRevision,
  utilizationFraction: number,
  rateCards: readonly ProviderRateCard[],
  fee: PaymentFee
): number {
  const cogs = estimateRevisionCogsAtUtilization(revision, utilizationFraction, rateCards);
  return computeMargin({ priceUsd: revision.priceUsd, cogsUsd: cogs, fee }).grossMarginFraction;
}

/**
 * Preview the pricing/margin side effects of a proposed capability route change.
 *
 * This deliberately does not mutate plans or policies. Dashboard/API callers use
 * it before committing a vendor change so missing rate cards and margin regressions
 * are visible and auditable.
 */
export function previewVendorChangeSideEffects(
  input: VendorChangePreviewInput
): VendorChangeSideEffectPreview {
  const fee = input.fee ?? PADDLE_FEE;
  const target = input.targetGrossMarginFraction ?? 0.5;
  const missingRateCardSkus = input.requiredSkus.filter(
    (sku) => !hasRateCard(input.rateCards, input.toVendorId, sku)
  );

  // Until per-capability COGS routing is implemented, margin deltas are derived
  // from the supplied rate cards. When the new vendor has no cards, the preview
  // explicitly requires pricing verification and leaves delta at 0 so operators
  // see the missing-data blocker instead of a false margin regression.
  const rateCardsResolved = missingRateCardSkus.length === 0;
  const paidRevisions = input.revisions.filter((revision) => revision.planSlug !== 'trial');
  const plansBelowTarget = new Set<string>();
  let beforeP50 = 0;
  let afterP50 = 0;
  let beforeP95 = 0;
  let afterP95 = 0;

  for (const revision of paidRevisions) {
    const p50 = grossMarginFor(revision, 0.5, input.rateCards, fee);
    const p95 = grossMarginFor(revision, 0.95, input.rateCards, fee);
    beforeP50 += p50;
    afterP50 += p50;
    beforeP95 += p95;
    afterP95 += p95;
    if (p50 < target || p95 < target) plansBelowTarget.add(revision.planSlug);
  }

  const divisor = Math.max(1, paidRevisions.length);
  return {
    capability: input.capability,
    fromVendorId: input.fromVendorId,
    toVendorId: input.toVendorId,
    rateCardsResolved,
    missingRateCardSkus,
    marginDeltaP50: rateCardsResolved ? afterP50 / divisor - beforeP50 / divisor : 0,
    marginDeltaP95: rateCardsResolved ? afterP95 / divisor - beforeP95 / divisor : 0,
    plansBelowTarget: [...plansBelowTarget].sort(),
    requiresPricingVerification: !rateCardsResolved,
  };
}
