import { DEFAULT_PLAN_REVISIONS, SEED_RATE_CARDS } from '@lumen/billing-core';
import { describe, expect, it } from 'vitest';
import { buildAdminMarginRows } from './admin-margins.js';
import { formatPercent, formatUsd, minutesLabel } from './format.js';
import { buildPricingCards } from './pricing-cards.js';

describe('format helpers', () => {
  it('formats USD and percent', () => {
    expect(formatUsd(29)).toBe('$29.00');
    expect(formatUsd(29, 0)).toBe('$29');
    expect(formatPercent(0.573)).toBe('57.3%');
  });

  it('labels minutes as hours when >= 60', () => {
    expect(minutesLabel(60)).toBe('1 hr');
    expect(minutesLabel(90)).toBe('1.5 hr');
    expect(minutesLabel(45)).toBe('45 min');
  });
});

describe('buildPricingCards', () => {
  const cards = buildPricingCards(DEFAULT_PLAN_REVISIONS);

  it('excludes the private trial plan', () => {
    expect(cards.some((c) => c.slug === 'trial')).toBe(false);
  });

  it('orders cards cheapest-first', () => {
    const prices = cards.map((c) => c.priceUsd);
    expect(prices).toEqual([...prices].sort((a, b) => a - b));
  });

  it('highlights the middle plan', () => {
    const highlighted = cards.filter((c) => c.highlighted);
    expect(highlighted).toHaveLength(1);
    expect(highlighted[0]?.slug).toBe('pro');
  });

  it('renders included hours and overage', () => {
    const pro = cards.find((c) => c.slug === 'pro');
    expect(pro?.includedLabel).toBe('20 hr included');
    expect(pro?.overageLabel).toBe('then $0.90/hr');
    expect(pro?.priceLabel).toBe('$29');
  });
});

describe('buildAdminMarginRows', () => {
  const rows = buildAdminMarginRows(DEFAULT_PLAN_REVISIONS, SEED_RATE_CARDS);

  it('computes a row per revision', () => {
    expect(rows).toHaveLength(DEFAULT_PLAN_REVISIONS.length);
  });

  it('flags the free trial as a loss leader', () => {
    const trial = rows.find((r) => r.slug === 'trial');
    expect(trial?.health).toBe('loss');
  });

  it('keeps paid plans out of loss territory', () => {
    for (const r of rows.filter((x) => x.slug !== 'trial')) {
      expect(r.health).not.toBe('loss');
    }
  });

  it('reports a finite break-even for paid plans', () => {
    const pro = rows.find((r) => r.slug === 'pro');
    expect(pro?.breakEvenHoursLabel).toMatch(/hr$/);
  });
});
