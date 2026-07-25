import { describe, expect, it } from 'vitest';
import { estimateMeetingCogs, llmCostUsd, sttCostUsd } from './cogs.js';
import { AI_CREDIT_USD, creditsForLlmUsage, secondsToMinutes, usdToCredits } from './credits.js';
import {
  PADDLE_FEE,
  breakEvenHours,
  computeMargin,
  netRevenueUsd,
  paymentFeeUsd,
} from './margin.js';

describe('sttCostUsd', () => {
  it('costs one enhanced hour at $0.56', () => {
    expect(sttCostUsd(3600, 0.56)).toBeCloseTo(0.56, 6);
  });

  it('is per-second (half hour = half cost)', () => {
    expect(sttCostUsd(1800, 0.56)).toBeCloseTo(0.28, 6);
  });

  it('rejects negative input', () => {
    expect(() => sttCostUsd(-1, 0.56)).toThrow(RangeError);
  });
});

describe('llmCostUsd', () => {
  it('prices a recap (~30k in, 16k out on gpt-5-nano)', () => {
    // 30k * 0.05/1M + 16k * 0.40/1M = 0.0015 + 0.0064
    expect(llmCostUsd(30_000, 16_000, 0.05, 0.4)).toBeCloseTo(0.0079, 6);
  });
});

describe('estimateMeetingCogs', () => {
  it('doubles STT when batch is also run (the waste we fix)', () => {
    const withBatch = estimateMeetingCogs({
      liveSeconds: 3600,
      liveRatePerHourUsd: 0.56,
      batchSeconds: 3600,
      batchRatePerHourUsd: 0.4,
    });
    expect(withBatch.liveSttUsd).toBeCloseTo(0.56, 6);
    expect(withBatch.batchSttUsd).toBeCloseTo(0.4, 6);
    expect(withBatch.totalUsd).toBeCloseTo(0.96, 6);
  });

  it('skips batch cost when batchSeconds omitted', () => {
    const liveOnly = estimateMeetingCogs({ liveSeconds: 3600, liveRatePerHourUsd: 0.56 });
    expect(liveOnly.batchSttUsd).toBe(0);
    expect(liveOnly.totalUsd).toBeCloseTo(0.56, 6);
  });

  it('adds recap cost when token rates supplied', () => {
    const r = estimateMeetingCogs({
      liveSeconds: 3600,
      liveRatePerHourUsd: 0.56,
      recapInTokens: 30_000,
      recapOutTokens: 16_000,
      recapInRatePerMTokUsd: 0.05,
      recapOutRatePerMTokUsd: 0.4,
    });
    expect(r.recapUsd).toBeCloseTo(0.0079, 6);
  });
});

describe('credits', () => {
  it('1 credit == $0.001', () => {
    expect(AI_CREDIT_USD).toBe(0.001);
  });

  it('rounds up and never charges 0 for non-zero spend', () => {
    expect(usdToCredits(0)).toBe(0);
    expect(usdToCredits(0.0000001)).toBe(1);
    expect(usdToCredits(0.008)).toBe(8);
  });

  it('prices a recap regen at ~8 credits', () => {
    expect(creditsForLlmUsage(30_000, 16_000, 0.05, 0.4)).toBe(8);
  });

  it('converts seconds to whole minutes (rounded up)', () => {
    expect(secondsToMinutes(0)).toBe(0);
    expect(secondsToMinutes(1)).toBe(1);
    expect(secondsToMinutes(61)).toBe(2);
  });
});

describe('margin', () => {
  it('applies Paddle fee (5% + $0.50)', () => {
    expect(paymentFeeUsd(29, PADDLE_FEE)).toBeCloseTo(29 * 0.05 + 0.5, 6);
    expect(netRevenueUsd(29, PADDLE_FEE)).toBeCloseTo(29 - (29 * 0.05 + 0.5), 6);
  });

  it('computes Pro margin at full STT utilization ~60%+', () => {
    // 20h enhanced = $11.2 STT; ignore AI here.
    const m = computeMargin({ priceUsd: 29, cogsUsd: 11.2 });
    expect(m.grossMarginFraction).toBeGreaterThan(0.55);
    expect(m.grossMarginFraction).toBeLessThan(0.62);
  });

  it('break-even hours warns that flat-unlimited at $29 is unviable', () => {
    // ~$0.0068/min blended -> ~70 hours, far above 20h included.
    const h = breakEvenHours({ priceUsd: 29, blendedCostPerMinuteUsd: 0.0068 });
    expect(h).toBeGreaterThan(60);
  });

  it('returns infinite break-even for zero marginal cost', () => {
    expect(breakEvenHours({ priceUsd: 29, blendedCostPerMinuteUsd: 0 })).toBe(
      Number.POSITIVE_INFINITY
    );
  });
});

describe('cross-meeting ask margin ceiling (LUM-0059 Gap 3)', () => {
  // The desktop caps retrieved context at 12 snippets (MAX_TOTAL_SNIPPETS in
  // cross_meeting_search.rs), each a merged ±1-turn window of roughly ≤400
  // tokens, plus ~700 tokens of prompt scaffolding and a 1024-token output cap.
  // This test pins the WORST-CASE cost of one ask against the credit model: if
  // a rate change or a cap increase pushes a single ask past the ceiling, this
  // fails and the margin model must be revisited before shipping.
  const WORST_CASE_IN_TOKENS = 12 * 400 + 700;
  const WORST_CASE_OUT_TOKENS = 1024;
  // Gemini Flash-class chat rates used by the managed proxy today ($/MTok).
  const CHAT_IN_RATE = 0.1;
  const CHAT_OUT_RATE = 0.4;

  it('one worst-case ask stays within 2 AI credits at current chat rates', () => {
    const credits = creditsForLlmUsage(
      WORST_CASE_IN_TOKENS,
      WORST_CASE_OUT_TOKENS,
      CHAT_IN_RATE,
      CHAT_OUT_RATE
    );
    expect(credits).toBeLessThanOrEqual(2);
  });

  it('the retrieval context dominates but stays under one cent per ask', () => {
    const usd = llmCostUsd(
      WORST_CASE_IN_TOKENS,
      WORST_CASE_OUT_TOKENS,
      CHAT_IN_RATE,
      CHAT_OUT_RATE
    );
    expect(usd).toBeLessThan(0.01);
  });
});
