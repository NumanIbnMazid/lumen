import { describe, expect, it } from 'vitest';
import { DEFAULT_PLAN_REVISIONS, SEED_RATE_CARDS } from './catalog.js';
import {
  DEFAULT_UTILIZATION_FRACTIONS,
  buildUtilizationMarginRows,
  utilizationMarginBandsForRevision,
} from './utilization-margin.js';

describe('buildUtilizationMarginRows', () => {
  it('emits P50/P95/full bands for paid plans', () => {
    const rows = buildUtilizationMarginRows(DEFAULT_PLAN_REVISIONS, SEED_RATE_CARDS);
    const pro = rows.filter((r) => r.planSlug === 'pro');
    expect(pro).toHaveLength(DEFAULT_UTILIZATION_FRACTIONS.length);
    expect(pro.map((r) => r.utilizationFraction)).toEqual([0.5, 0.95, 1]);
    expect(pro.every((r) => r.priceUsd > 0)).toBe(true);
  });

  it('scales COGS down at lower utilization', () => {
    const revision = DEFAULT_PLAN_REVISIONS.find((p) => p.planSlug === 'pro');
    expect(revision).toBeDefined();
    if (!revision) throw new Error('expected pro revision');
    const bands = utilizationMarginBandsForRevision(revision, SEED_RATE_CARDS);
    const p50 = bands.find((b) => b.utilizationFraction === 0.5);
    const full = bands.find((b) => b.utilizationFraction === 1);
    expect(p50).toBeDefined();
    expect(full).toBeDefined();
    if (!p50 || !full) return;
    expect(p50.cogsUsd).toBeLessThan(full.cogsUsd);
    expect(p50.grossMarginFraction).toBeGreaterThan(full.grossMarginFraction);
  });
});
