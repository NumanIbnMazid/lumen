import type { PlanRevision, ProviderRateCard } from '@lumen/shared-contracts';
import { makeRateLookup } from './catalog.js';
import { type VendorForCapability, estimateRevisionCogsUsd } from './drift.js';
import { PADDLE_FEE, type PaymentFee, computeMargin } from './margin.js';

export const DEFAULT_UTILIZATION_FRACTIONS = [0.5, 0.95, 1] as const;
export type UtilizationFraction = (typeof DEFAULT_UTILIZATION_FRACTIONS)[number];

export interface UtilizationMarginRow {
  revisionId: string;
  planSlug: string;
  displayName: string;
  utilizationFraction: number;
  utilizationLabel: string;
  priceUsd: number;
  cogsUsd: number;
  grossMarginFraction: number;
  health: 'good' | 'thin' | 'loss';
}

function health(grossProfitUsd: number, fraction: number): UtilizationMarginRow['health'] {
  if (grossProfitUsd < 0) return 'loss';
  if (fraction < 0.5) return 'thin';
  return 'good';
}

function scaledRevision(revision: PlanRevision, utilizationFraction: number): PlanRevision {
  const f = Math.min(1, Math.max(0, utilizationFraction));
  return {
    ...revision,
    includedMinutes: Math.round(revision.includedMinutes * f),
    aiCredits: Math.round(revision.aiCredits * f),
  };
}

export function estimateRevisionCogsAtUtilization(
  revision: PlanRevision,
  utilizationFraction: number,
  rateCards: readonly ProviderRateCard[],
  vendorFor?: VendorForCapability
): number {
  const rates = makeRateLookup(rateCards);
  return estimateRevisionCogsUsd(scaledRevision(revision, utilizationFraction), rates, vendorFor);
}

export function buildUtilizationMarginRows(
  revisions: readonly PlanRevision[],
  rateCards: readonly ProviderRateCard[],
  fractions: readonly number[] = DEFAULT_UTILIZATION_FRACTIONS,
  fee: PaymentFee = PADDLE_FEE
): UtilizationMarginRow[] {
  const rates = makeRateLookup(rateCards);
  const out: UtilizationMarginRow[] = [];
  for (const revision of revisions.filter((r) => r.planSlug !== 'trial')) {
    for (const fraction of fractions) {
      const scaled = scaledRevision(revision, fraction);
      const cogs = estimateRevisionCogsUsd(scaled, rates);
      const margin = computeMargin({ priceUsd: revision.priceUsd, cogsUsd: cogs, fee });
      out.push({
        revisionId: revision.id,
        planSlug: revision.planSlug,
        displayName: revision.displayName,
        utilizationFraction: fraction,
        utilizationLabel: `${Math.round(fraction * 100)}%`,
        priceUsd: revision.priceUsd,
        cogsUsd: cogs,
        grossMarginFraction: margin.grossMarginFraction,
        health: health(margin.grossProfitUsd, margin.grossMarginFraction),
      });
    }
  }
  return out;
}

/** P50 / P95 / full margin for a single revision (plan studio detail). */
export function utilizationMarginBandsForRevision(
  revision: PlanRevision,
  rateCards: readonly ProviderRateCard[],
  fee?: PaymentFee
): UtilizationMarginRow[] {
  return buildUtilizationMarginRows(
    [revision],
    rateCards,
    DEFAULT_UTILIZATION_FRACTIONS,
    fee
  ).filter((r) => r.revisionId === revision.id);
}
