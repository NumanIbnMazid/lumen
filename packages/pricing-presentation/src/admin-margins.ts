import {
  type PaymentFee,
  breakEvenHours,
  computeMargin,
  estimateRevisionCogsUsd,
  liveSkuForAccuracy,
  makeRateLookup,
} from '@lumen/billing-core';
import type { PlanRevision, ProviderRateCard } from '@lumen/shared-contracts';
import { formatPercent, formatUsd } from './format.js';

/** Admin table row summarising a plan revision's unit economics. */
export interface AdminMarginRowVM {
  revisionId: string;
  slug: string;
  name: string;
  priceLabel: string;
  /** Variable COGS if the subscriber fully consumes included minutes + credits. */
  cogsAtFullUtilLabel: string;
  netRevenueLabel: string;
  grossMarginLabel: string;
  grossMarginFraction: number;
  breakEvenHoursLabel: string;
  /** Margin health flag for quick scanning in the dashboard. */
  health: 'good' | 'thin' | 'loss';
}

function health(grossProfitUsd: number, fraction: number): AdminMarginRowVM['health'] {
  if (grossProfitUsd < 0) return 'loss';
  if (fraction < 0.5) return 'thin';
  return 'good';
}

/** Build admin margin rows for every revision given the current rate cards. */
export function buildAdminMarginRows(
  revisions: readonly PlanRevision[],
  rateCards: readonly ProviderRateCard[],
  fee?: PaymentFee
): AdminMarginRowVM[] {
  const rates = makeRateLookup(rateCards);
  return revisions.map((r) => {
    const cogs = estimateRevisionCogsUsd(r, rates);
    const margin = computeMargin({ priceUsd: r.priceUsd, cogsUsd: cogs, ...(fee ? { fee } : {}) });
    const liveRate = rates('speechmatics', liveSkuForAccuracy(r.technical.liveAccuracy.value));
    const beHours = breakEvenHours({
      priceUsd: r.priceUsd,
      blendedCostPerMinuteUsd: liveRate / 60,
      ...(fee ? { fee } : {}),
    });
    return {
      revisionId: r.id,
      slug: r.planSlug,
      name: r.displayName,
      priceLabel: r.priceUsd === 0 ? 'Free' : formatUsd(r.priceUsd, 0),
      cogsAtFullUtilLabel: formatUsd(cogs),
      netRevenueLabel: formatUsd(margin.netRevenueUsd),
      grossMarginLabel: formatPercent(margin.grossMarginFraction),
      grossMarginFraction: margin.grossMarginFraction,
      breakEvenHoursLabel: Number.isFinite(beHours) ? `${beHours.toFixed(1)} hr` : '∞',
      health: health(margin.grossProfitUsd, margin.grossMarginFraction),
    };
  });
}
