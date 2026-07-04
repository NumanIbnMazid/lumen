import { SEED_RATE_CARDS } from '@lumen/billing-core';
import { describe, expect, it } from 'vitest';
import {
  buildInternalUsageBreakdown,
  buildVendorCostSummary,
  mergeSpeechmaticsBreakdownWithSnapshots,
  portalBreakdownRowsFromEntries,
} from './vendor-usage-breakdown.js';

describe('portalBreakdownRowsFromEntries', () => {
  it('allocates invoice cost proportionally by seconds', () => {
    const rows = portalBreakdownRowsFromEntries(
      [
        { channel: 'rt_enhanced', billableSeconds: 18 * 3600 },
        { channel: 'rt_standard', billableSeconds: 2 * 3600 },
      ],
      6.51
    );
    const total = rows.reduce((s, r) => s + (r.portalCostUsd ?? 0), 0);
    expect(total).toBeCloseTo(6.51, 2);
    expect(rows[0]?.portalBillableSeconds).toBe(18 * 3600);
  });
});

describe('buildVendorCostSummary', () => {
  it('flags low ledger coverage vs portal hours', () => {
    const { costSummary } = buildVendorCostSummary({
      usageBreakdown: [
        {
          id: 'x',
          label: 'Live STT',
          provider: 'speechmatics',
          channel: 'rt_enhanced',
          billableSeconds: 3600 * 6,
          internalEstCostUsd: 3,
          vendorApiCostUsd: null,
          portalCostUsd: null,
        },
      ],
      snapshots: [
        {
          id: 'p1',
          provider: 'speechmatics',
          periodStart: 0,
          periodEnd: 1,
          billableSeconds: 3600 * 32,
          inTokens: null,
          outTokens: null,
          reportedCostUsd: 6.51,
          source: 'speechmatics_portal',
          fetchedAt: 1,
        },
      ],
    });
    expect(costSummary.portalInvoiceCostUsd).toBe(6.51);
    expect(costSummary.ledgerCoverageNote).toContain('Portal hours are much higher');
  });
});

describe('mergeSpeechmaticsBreakdownWithSnapshots', () => {
  it('merges portal channel rows with internal ingest', () => {
    const internal = buildInternalUsageBreakdown(
      [
        {
          kind: 'stt.stream.tick',
          eventCount: 28,
          billableSeconds: 3600 * 6.46,
          inTokens: 0,
          outTokens: 0,
          estCostUsd: 0,
        },
      ],
      SEED_RATE_CARDS
    );
    const merged = mergeSpeechmaticsBreakdownWithSnapshots({
      internalRows: internal,
      snapshots: [
        {
          id: 'portal',
          provider: 'speechmatics',
          periodStart: 0,
          periodEnd: 1,
          billableSeconds: 3600 * 32,
          inTokens: null,
          outTokens: null,
          reportedCostUsd: 6.51,
          source: 'speechmatics_portal',
          fetchedAt: 1,
          usageBreakdown: portalBreakdownRowsFromEntries(
            [
              { channel: 'rt_enhanced', billableSeconds: 18 * 3600 },
              { channel: 'rt_standard', billableSeconds: 2 * 3600 },
              { channel: 'batch_standard', billableSeconds: 7 * 3600 },
              { channel: 'batch_enhanced', billableSeconds: 4 * 3600 },
            ],
            6.51
          ),
        },
      ],
      rateCards: SEED_RATE_CARDS,
    });
    expect(merged.some((r) => r.channel === 'rt_enhanced')).toBe(true);
    expect(merged.filter((r) => r.provider === 'speechmatics')).toHaveLength(4);
  });
});
