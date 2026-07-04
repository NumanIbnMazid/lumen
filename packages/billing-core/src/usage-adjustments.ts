import type { UsageAdjustmentTotals } from '@lumen/shared-contracts';

export const MAX_USAGE_BONUS_MINUTES = 10_000;
export const MAX_USAGE_BONUS_CREDITS = 10_000;

export const EMPTY_USAGE_ADJUSTMENT_TOTALS: UsageAdjustmentTotals = {
  bonusMinutes: 0,
  bonusAiCredits: 0,
  reducedMinutes: 0,
  reducedAiCredits: 0,
};

export type UsageAdjustmentValidationError =
  | 'empty_adjustment'
  | 'minutes_exceeds_max'
  | 'credits_exceeds_max'
  | 'reduction_exceeds_minutes_used'
  | 'reduction_exceeds_credits_used';

export function effectiveMinutesUsed(rawUsed: number, totals: UsageAdjustmentTotals): number {
  return Math.max(0, rawUsed - totals.reducedMinutes);
}

export function effectiveAiCreditsUsed(rawUsed: number, totals: UsageAdjustmentTotals): number {
  return Math.max(0, rawUsed - totals.reducedAiCredits);
}

export function effectiveIncludedMinutes(base: number, totals: UsageAdjustmentTotals): number {
  return base + totals.bonusMinutes;
}

export function effectiveIncludedCredits(base: number, totals: UsageAdjustmentTotals): number {
  return base + totals.bonusAiCredits;
}

export function validateUsageAdjustment(args: {
  direction: 'bonus' | 'usage_reduction';
  minutes: number;
  aiCredits: number;
  minutesUsed: number;
  aiCreditsUsed: number;
  existingTotals?: UsageAdjustmentTotals;
}): UsageAdjustmentValidationError | null {
  const minutes = args.minutes;
  const aiCredits = args.aiCredits;
  if (minutes === 0 && aiCredits === 0) return 'empty_adjustment';

  const totals = args.existingTotals ?? EMPTY_USAGE_ADJUSTMENT_TOTALS;
  const effectiveMinutes = effectiveMinutesUsed(args.minutesUsed, totals);
  const effectiveCredits = effectiveAiCreditsUsed(args.aiCreditsUsed, totals);

  if (args.direction === 'bonus') {
    if (minutes > MAX_USAGE_BONUS_MINUTES) return 'minutes_exceeds_max';
    if (aiCredits > MAX_USAGE_BONUS_CREDITS) return 'credits_exceeds_max';
    return null;
  }

  if (minutes > effectiveMinutes) return 'reduction_exceeds_minutes_used';
  if (aiCredits > effectiveCredits) return 'reduction_exceeds_credits_used';
  return null;
}
