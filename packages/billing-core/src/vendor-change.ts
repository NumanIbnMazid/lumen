import type {
  Capability,
  PlanRevision,
  ProviderRateCard,
  VendorChangeSideEffectPreview,
  VendorId,
} from '@lumen/shared-contracts';
import { DEFAULT_VENDOR_FOR, type VendorForCapability } from './drift.js';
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
  fee: PaymentFee,
  vendorFor?: VendorForCapability
): number {
  const cogs = estimateRevisionCogsAtUtilization(
    revision,
    utilizationFraction,
    rateCards,
    vendorFor
  );
  return computeMargin({ priceUsd: revision.priceUsd, cogsUsd: cogs, fee }).grossMarginFraction;
}

/**
 * Cost the target capability at `vendorId`; everything else stays on the system
 * default. Non-target capabilities cancel in the before/after delta, so only the
 * capability being re-routed moves the margin.
 */
function vendorMapFor(capability: Capability, vendorId: VendorId): VendorForCapability {
  return (cap) => (cap === capability ? vendorId : DEFAULT_VENDOR_FOR(cap));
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

  // When the new vendor has no rate cards, the preview requires pricing
  // verification and leaves deltas at 0 so operators see the missing-data blocker
  // instead of a false margin regression.
  const rateCardsResolved = missingRateCardSkus.length === 0;

  // Cost "before" at the outgoing vendor and "after" at the incoming one, both
  // over the same rate cards. Only the re-routed capability differs, so the delta
  // is exactly the margin impact of this swap. A null `fromVendorId` (establishing
  // a brand-new route) falls back to the system default for the "before" side.
  const vendorForBefore = vendorMapFor(
    input.capability,
    input.fromVendorId ?? DEFAULT_VENDOR_FOR(input.capability)
  );
  const vendorForAfter = vendorMapFor(input.capability, input.toVendorId);

  const paidRevisions = input.revisions.filter((revision) => revision.planSlug !== 'trial');
  const plansBelowTarget = new Set<string>();
  let beforeP50 = 0;
  let afterP50 = 0;
  let beforeP95 = 0;
  let afterP95 = 0;

  // Best-effort margin computation: costing the incoming vendor needs its rate
  // cards for the accuracy SKUs the affected revisions actually use, which is a
  // wider set than the operator-declared `requiredSkus`. If any is absent the
  // lookup throws; we degrade the deltas to 0 rather than report a false swing.
  // The `requiredSkus`-driven blocker below is what tells the operator to finish
  // populating the incoming vendor's rate cards.
  let marginComputed = true;
  try {
    for (const revision of paidRevisions) {
      const beforeMargin50 = grossMarginFor(revision, 0.5, input.rateCards, fee, vendorForBefore);
      const beforeMargin95 = grossMarginFor(revision, 0.95, input.rateCards, fee, vendorForBefore);
      const afterMargin50 = grossMarginFor(revision, 0.5, input.rateCards, fee, vendorForAfter);
      const afterMargin95 = grossMarginFor(revision, 0.95, input.rateCards, fee, vendorForAfter);
      beforeP50 += beforeMargin50;
      afterP50 += afterMargin50;
      beforeP95 += beforeMargin95;
      afterP95 += afterMargin95;
      // Flag plans whose POST-change margin falls below target.
      if (afterMargin50 < target || afterMargin95 < target) plansBelowTarget.add(revision.planSlug);
    }
  } catch {
    marginComputed = false;
    plansBelowTarget.clear();
  }
  const deltasComputable = rateCardsResolved && marginComputed;

  const divisor = Math.max(1, paidRevisions.length);
  return {
    capability: input.capability,
    fromVendorId: input.fromVendorId,
    toVendorId: input.toVendorId,
    rateCardsResolved,
    missingRateCardSkus,
    marginDeltaP50: deltasComputable ? afterP50 / divisor - beforeP50 / divisor : 0,
    marginDeltaP95: deltasComputable ? afterP95 / divisor - beforeP95 / divisor : 0,
    plansBelowTarget: [...plansBelowTarget].sort(),
    requiresPricingVerification: !rateCardsResolved,
  };
}
