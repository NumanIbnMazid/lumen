import { vendorPriceLabel } from '@lumen/billing-core';
import type { ProviderRateCard } from '@lumen/shared-contracts';
import { formatUsd } from './format.js';

/** Human-readable unit cost (hourly STT shows /hr and /min). */
export function formatRateCardUnitCost(card: ProviderRateCard): string {
  if (card.unit === 'hour') {
    const perMin = card.unitCostUsd / 60;
    return `${formatUsd(card.unitCostUsd, 2)}/hr · ${formatUsd(perMin, 4)}/min`;
  }
  if (card.unit === 'mtok_in') {
    return `${formatUsd(card.unitCostUsd, 2)} / 1M input tokens`;
  }
  return `${formatUsd(card.unitCostUsd, 2)} / 1M output tokens`;
}

export function formatRateCardLabel(card: ProviderRateCard): string {
  return vendorPriceLabel(card.provider, card.sku, card.unit);
}

export function formatRateCardUnit(unit: ProviderRateCard['unit']): string {
  if (unit === 'hour') return 'hour (per-second billing)';
  if (unit === 'mtok_in') return '1M input tokens';
  return '1M output tokens';
}
