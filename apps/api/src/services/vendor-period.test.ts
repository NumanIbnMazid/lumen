import { describe, expect, it } from 'vitest';
import {
  parseVendorUsagePeriodQuery,
  resolveVendorUsagePeriod,
  startOfUtcMonth,
} from './vendor-period.js';

const JUL_2_2026 = Date.UTC(2026, 6, 2, 12, 0, 0);

describe('resolveVendorUsagePeriod', () => {
  it('resolves calendar MTD', () => {
    const p = resolveVendorUsagePeriod({ period: 'calendar_mtd' }, JUL_2_2026);
    expect(p.periodStart).toBe(Date.UTC(2026, 6, 1));
    expect(p.periodEnd).toBe(Date.UTC(2026, 7, 1));
    expect(p.mode).toBe('calendar_mtd');
  });

  it('resolves last month for July viewing', () => {
    const p = resolveVendorUsagePeriod({ period: 'calendar_last_month' }, JUL_2_2026);
    expect(p.periodStart).toBe(Date.UTC(2026, 5, 1));
    expect(p.periodEnd).toBe(Date.UTC(2026, 6, 1));
  });

  it('speechmatics prior invoice matches last month window', () => {
    const prior = resolveVendorUsagePeriod({ period: 'speechmatics_prior_invoice' }, JUL_2_2026);
    const last = resolveVendorUsagePeriod({ period: 'calendar_last_month' }, JUL_2_2026);
    expect(prior.periodStart).toBe(last.periodStart);
    expect(prior.periodEnd).toBe(last.periodEnd);
    expect(prior.label).toContain('Speechmatics');
  });

  it('speechmatics accruing matches MTD window', () => {
    const acc = resolveVendorUsagePeriod({ period: 'speechmatics_accruing' }, JUL_2_2026);
    const mtd = resolveVendorUsagePeriod({ period: 'calendar_mtd' }, JUL_2_2026);
    expect(acc.periodStart).toBe(mtd.periodStart);
    expect(acc.periodEnd).toBe(mtd.periodEnd);
  });

  it('resolves custom range', () => {
    const from = Date.UTC(2026, 5, 15);
    const to = Date.UTC(2026, 6, 10);
    const p = resolveVendorUsagePeriod({ period: 'custom', from, to }, JUL_2_2026);
    expect(p.periodStart).toBe(from);
    expect(p.periodEnd).toBe(to);
  });
});

describe('parseVendorUsagePeriodQuery', () => {
  it('defaults when period omitted', () => {
    const q = parseVendorUsagePeriodQuery({ fromMs: null, toMs: null });
    expect(q.period).toBeUndefined();
  });

  it('rejects custom without bounds', () => {
    expect(() =>
      parseVendorUsagePeriodQuery({ period: 'custom', fromMs: null, toMs: null })
    ).toThrow('invalid_period');
  });
});

describe('startOfUtcMonth', () => {
  it('anchors to UTC month boundary', () => {
    expect(startOfUtcMonth(JUL_2_2026)).toBe(Date.UTC(2026, 6, 1));
  });
});
