import { describe, expect, it } from 'vitest';
import {
  effectiveAiCreditsUsed,
  effectiveIncludedMinutes,
  effectiveMinutesUsed,
  validateUsageAdjustment,
} from './usage-adjustments.js';

describe('usage adjustments', () => {
  it('reduces effective usage without going below zero', () => {
    const totals = {
      bonusMinutes: 0,
      bonusAiCredits: 0,
      reducedMinutes: 30,
      reducedAiCredits: 5,
    };
    expect(effectiveMinutesUsed(100, totals)).toBe(70);
    expect(effectiveAiCreditsUsed(3, totals)).toBe(0);
  });

  it('adds bonus minutes to included allowance', () => {
    expect(
      effectiveIncludedMinutes(1200, {
        bonusMinutes: 50,
        bonusAiCredits: 0,
        reducedMinutes: 0,
        reducedAiCredits: 0,
      })
    ).toBe(1250);
  });

  it('rejects usage reduction beyond recorded usage', () => {
    expect(
      validateUsageAdjustment({
        direction: 'usage_reduction',
        minutes: 101,
        aiCredits: 0,
        minutesUsed: 100,
        aiCreditsUsed: 0,
      })
    ).toBe('reduction_exceeds_minutes_used');
  });

  it('accounts for prior reductions when validating another reduction', () => {
    expect(
      validateUsageAdjustment({
        direction: 'usage_reduction',
        minutes: 60,
        aiCredits: 0,
        minutesUsed: 100,
        aiCreditsUsed: 0,
        existingTotals: {
          bonusMinutes: 0,
          bonusAiCredits: 0,
          reducedMinutes: 50,
          reducedAiCredits: 0,
        },
      })
    ).toBe('reduction_exceeds_minutes_used');
  });

  it('rejects bonus grants above configured max', () => {
    expect(
      validateUsageAdjustment({
        direction: 'bonus',
        minutes: 10_001,
        aiCredits: 0,
        minutesUsed: 0,
        aiCreditsUsed: 0,
      })
    ).toBe('minutes_exceeds_max');
  });
});
