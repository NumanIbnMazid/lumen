import { describe, expect, it } from 'vitest';
import { utcDateInputToEpoch, vendorUsageQueryString } from './vendor-period.js';

describe('vendorUsageQueryString', () => {
  it('encodes period mode', () => {
    expect(vendorUsageQueryString({ period: 'speechmatics_prior_invoice' })).toBe(
      '?period=speechmatics_prior_invoice'
    );
  });

  it('encodes custom range', () => {
    const q = vendorUsageQueryString({
      period: 'custom',
      from: 1,
      to: 2,
    });
    expect(q).toContain('period=custom');
    expect(q).toContain('from=1');
    expect(q).toContain('to=2');
  });
});

describe('utcDateInputToEpoch', () => {
  it('parses UTC midnight', () => {
    expect(utcDateInputToEpoch('2026-06-01')).toBe(Date.UTC(2026, 5, 1));
  });
});
