import { SEED_RATE_CARDS } from '@lumen/billing-core';
import { makeRateLookup } from '@lumen/billing-core';
import { describe, expect, it } from 'vitest';
import { recomputeUsageRowCostUsd } from './usage-enrich.js';

describe('recomputeUsageRowCostUsd', () => {
  const rates = makeRateLookup(SEED_RATE_CARDS);

  it('computes live STT cost when ledger stored zero', () => {
    const cost = recomputeUsageRowCostUsd(
      {
        kind: 'stt.stream.tick',
        billableSeconds: 3600,
        inTokens: 0,
        outTokens: 0,
        estCostUsd: 0,
        eventCount: 1,
      },
      rates,
      'enhanced'
    );
    expect(cost).toBeCloseTo(0.56, 2);
  });

  it('computes batch STT at standard rate', () => {
    const cost = recomputeUsageRowCostUsd(
      {
        kind: 'stt.batch.complete',
        billableSeconds: 3600,
        inTokens: 0,
        outTokens: 0,
        estCostUsd: 0,
        eventCount: 1,
      },
      rates,
      'standard'
    );
    expect(cost).toBeCloseTo(0.24, 2);
  });

  it('ignores legacy kind-as-channel aggregate fallback', () => {
    const cost = recomputeUsageRowCostUsd(
      {
        kind: 'stt.stream.tick',
        channel: 'stt.stream.tick',
        billableSeconds: 3600,
        inTokens: 0,
        outTokens: 0,
        estCostUsd: 0,
        eventCount: 28,
      },
      rates,
      'enhanced'
    );
    expect(cost).toBeCloseTo(0.56, 2);
  });
});
