import { describe, expect, it } from 'vitest';
import { SEED_RATE_CARDS } from './catalog.js';
import { VENDOR_PRICING_REFERENCE, scanRateCardsForDrift } from './vendor-pricing.js';

describe('VENDOR_PRICING_REFERENCE vs SEED_RATE_CARDS', () => {
  it('keeps seed cards aligned with the vendor reference catalogue', () => {
    for (const card of SEED_RATE_CARDS) {
      // Zero-cost on-device vendors have no pricing-page reference; the drift
      // monitor skips them (detectDrift returns null when prev <= 0).
      if (card.unitCostUsd === 0) continue;
      const ref = VENDOR_PRICING_REFERENCE.find(
        (r) => r.provider === card.provider && r.sku === card.sku && r.unit === card.unit
      );
      expect(ref, `missing reference for ${card.provider}/${card.sku}/${card.unit}`).toBeTruthy();
      if (!ref) continue;
      expect(card.unitCostUsd).toBeCloseTo(ref.unitCostUsd, 6);
    }
  });
});

describe('scanRateCardsForDrift', () => {
  it('returns no drift when cards match reference', () => {
    expect(scanRateCardsForDrift(SEED_RATE_CARDS, VENDOR_PRICING_REFERENCE)).toEqual([]);
  });

  it('detects drift when rt_enhanced card is stale', () => {
    const hiked = SEED_RATE_CARDS.map((c) =>
      c.provider === 'speechmatics' && c.sku === 'rt_enhanced' ? { ...c, unitCostUsd: 0.4 } : c
    );
    const drifts = scanRateCardsForDrift(hiked, VENDOR_PRICING_REFERENCE);
    expect(drifts).toHaveLength(1);
    expect(drifts[0]?.provider).toBe('speechmatics');
    expect(drifts[0]?.sku).toBe('rt_enhanced');
    expect(drifts[0]?.observedUnitCostUsd).toBe(0.56);
  });
});
