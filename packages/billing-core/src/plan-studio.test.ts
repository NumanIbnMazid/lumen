import { describe, expect, it } from 'vitest';
import { SEED_RATE_CARDS } from './catalog.js';
import { DEFAULT_PLAN_REVISIONS } from './catalog.js';
import { buildPlanStudioSuggestions, buildRateCardComparisons } from './plan-studio.js';
import { VENDOR_PRICING_REFERENCE } from './vendor-pricing.js';

describe('buildRateCardComparisons', () => {
  it('marks seeded cards in sync with the official reference catalogue', () => {
    const rows = buildRateCardComparisons(SEED_RATE_CARDS, VENDOR_PRICING_REFERENCE);
    expect(rows.every((r) => r.status === 'in_sync')).toBe(true);
    expect(rows.every((r) => r.vendorSourceUrl.startsWith('https://'))).toBe(true);
  });

  it('detects drift when stored cost differs from vendor list price', () => {
    const drifted = SEED_RATE_CARDS.map((c) =>
      c.sku === 'rt_enhanced' ? { ...c, unitCostUsd: 0.4 } : c
    );
    const row = buildRateCardComparisons(drifted, VENDOR_PRICING_REFERENCE).find(
      (r) => r.sku === 'rt_enhanced'
    );
    expect(row?.status).toBe('drift');
    expect(row?.vendorSourceUrl).toBe('https://www.speechmatics.com/pricing');
  });
});

describe('buildPlanStudioSuggestions', () => {
  it('returns suggestions for paid plan revisions', () => {
    const suggestions = buildPlanStudioSuggestions(DEFAULT_PLAN_REVISIONS, SEED_RATE_CARDS);
    expect(suggestions.length).toBeGreaterThan(0);
    expect(suggestions.every((s) => s.planSlug !== 'trial')).toBe(true);
    expect(suggestions[0]?.bullets.length).toBeGreaterThan(0);
  });
});
