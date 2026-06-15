import type { PlanRevision, Provider, ProviderRateCard, RateUnit } from '@lumen/shared-contracts';
import { makeRateLookup } from './catalog.js';
import { estimateRevisionCogsUsd, liveSkuForAccuracy } from './drift.js';
import { PADDLE_FEE, type PaymentFee, breakEvenHours, computeMargin } from './margin.js';
import type { VendorPriceObservation } from './vendor-pricing.js';

export interface RateCardComparisonRow {
  cardId: string | null;
  provider: Provider;
  sku: string;
  unit: RateUnit;
  label: string;
  storedUnitCostUsd: number | null;
  vendorUnitCostUsd: number;
  /** Vendor vs stored, signed. Null when no stored card. */
  deltaFraction: number | null;
  status: 'in_sync' | 'drift' | 'missing_card';
  vendorSource: string;
  vendorSourceUrl: string;
}

export function lookupVendorReference(
  provider: Provider,
  sku: string,
  unit: RateUnit,
  reference: readonly VendorPriceObservation[]
): VendorPriceObservation | undefined {
  return reference.find((r) => r.provider === provider && r.sku === sku && r.unit === unit);
}

/** Compare stored dashboard rate cards against the official vendor reference catalogue. */
export function buildRateCardComparisons(
  cards: readonly ProviderRateCard[],
  reference: readonly VendorPriceObservation[],
  thresholdFraction = 0.05
): RateCardComparisonRow[] {
  return reference.map((ref) => {
    const card = cards.find(
      (c) => c.provider === ref.provider && c.sku === ref.sku && c.unit === ref.unit
    );
    if (!card) {
      return {
        cardId: null,
        provider: ref.provider,
        sku: ref.sku,
        unit: ref.unit,
        label: ref.label,
        storedUnitCostUsd: null,
        vendorUnitCostUsd: ref.unitCostUsd,
        deltaFraction: null,
        status: 'missing_card',
        vendorSource: ref.source,
        vendorSourceUrl: ref.sourceUrl ?? '',
      };
    }
    const delta =
      card.unitCostUsd > 0 ? (ref.unitCostUsd - card.unitCostUsd) / card.unitCostUsd : 0;
    const drift = Math.abs(delta) >= thresholdFraction;
    return {
      cardId: card.id,
      provider: ref.provider,
      sku: ref.sku,
      unit: ref.unit,
      label: ref.label,
      storedUnitCostUsd: card.unitCostUsd,
      vendorUnitCostUsd: ref.unitCostUsd,
      deltaFraction: delta,
      status: drift ? 'drift' : 'in_sync',
      vendorSource: ref.source,
      vendorSourceUrl: ref.sourceUrl ?? '',
    };
  });
}

export interface PlanStudioSuggestion {
  revisionId: string;
  planSlug: string;
  displayName: string;
  currentPriceUsd: number;
  suggestedMinPriceUsd: number;
  cogsAtFullUtilUsd: number;
  currentMarginFraction: number;
  targetMarginFraction: number;
  breakEvenHours: number;
  includedHours: number;
  health: 'good' | 'thin' | 'loss';
  bullets: string[];
}

/** Minimum list price to hit target gross margin at full utilization (after Paddle fee). */
export function suggestMinPriceForMargin(
  cogsUsd: number,
  targetMargin: number,
  fee: PaymentFee = PADDLE_FEE
): number {
  if (cogsUsd <= 0 || targetMargin >= 1) return 0;
  const netNeeded = cogsUsd / (1 - targetMargin);
  const price = (netNeeded + fee.fixedUsd) / (1 - fee.rate);
  return Math.ceil(price * 100) / 100;
}

function marginHealth(grossProfitUsd: number, fraction: number): PlanStudioSuggestion['health'] {
  if (grossProfitUsd < 0) return 'loss';
  if (fraction < 0.5) return 'thin';
  return 'good';
}

/** Economics + actionable suggestions for each public plan revision. */
export function buildPlanStudioSuggestions(
  revisions: readonly PlanRevision[],
  rateCards: readonly ProviderRateCard[],
  targetMarginFraction = 0.55,
  fee: PaymentFee = PADDLE_FEE
): PlanStudioSuggestion[] {
  const rates = makeRateLookup(rateCards);
  return revisions
    .filter((r) => r.planSlug !== 'trial')
    .map((r) => {
      const cogs = estimateRevisionCogsUsd(r, rates);
      const margin = computeMargin({ priceUsd: r.priceUsd, cogsUsd: cogs, fee });
      const liveRate = rates('speechmatics', liveSkuForAccuracy(r.technical.liveAccuracy.value));
      const beHours = breakEvenHours({
        priceUsd: r.priceUsd,
        blendedCostPerMinuteUsd: liveRate / 60,
        fee,
      });
      const includedHours = r.includedMinutes / 60;
      const suggestedMin = suggestMinPriceForMargin(cogs, targetMarginFraction, fee);
      const bullets: string[] = [];

      if (margin.grossMarginFraction < targetMarginFraction) {
        bullets.push(
          `At full utilization, gross margin is ${(margin.grossMarginFraction * 100).toFixed(0)}% — below the ${(targetMarginFraction * 100).toFixed(0)}% target. Consider raising price to at least $${suggestedMin.toFixed(2)}/mo or reducing included minutes/credits.`
        );
      } else {
        bullets.push(
          `Healthy ${(margin.grossMarginFraction * 100).toFixed(0)}% gross margin at full utilization under current vendor rates.`
        );
      }

      if (Number.isFinite(beHours) && includedHours > beHours * 1.1) {
        bullets.push(
          `Included ${includedHours.toFixed(1)} hr exceeds ~${beHours.toFixed(1)} hr break-even on STT alone — heavy users may erode margin unless overage covers the gap.`
        );
      }

      if (r.overageUsdPerHour <= 0 && r.includedMinutes > 0) {
        bullets.push(
          'No overage rate configured — subscribers who exceed included minutes are not metered.'
        );
      }

      if (r.technical.liveAccuracy.value === 'enhanced') {
        bullets.push(
          'Uses enhanced live STT — monitor Speechmatics pricing page for drift (higher COGS SKU).'
        );
      }

      return {
        revisionId: r.id,
        planSlug: r.planSlug,
        displayName: r.displayName,
        currentPriceUsd: r.priceUsd,
        suggestedMinPriceUsd: suggestedMin,
        cogsAtFullUtilUsd: cogs,
        currentMarginFraction: margin.grossMarginFraction,
        targetMarginFraction: targetMarginFraction,
        breakEvenHours: beHours,
        includedHours,
        health: marginHealth(margin.grossProfitUsd, margin.grossMarginFraction),
        bullets,
      };
    });
}
