import { VENDOR_PRICING_REFERENCE, lookupVendorReference } from '@lumen/billing-core';
import type { ProviderRateCard } from '@lumen/shared-contracts';

export function vendorRefForCard(card: ProviderRateCard) {
  return lookupVendorReference(card.provider, card.sku, card.unit, VENDOR_PRICING_REFERENCE);
}
