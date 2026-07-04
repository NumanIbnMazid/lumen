import { llmCostUsd } from './cogs.js';

/**
 * AI-credit accounting for the abusable, on-demand AI actions (assistant chat
 * and recap regeneration). Credits decouple the user-facing budget from raw
 * vendor token pricing so model swaps don't require re-pricing plans.
 *
 * 1 AI credit == $0.001 of underlying LLM spend. Example: a recap (~$0.008)
 * costs ~8 credits; a chat message (~$0.002) costs ~2 credits. A plan granting
 * 6000 credits is a ~$6 monthly LLM budget.
 */
export const AI_CREDIT_USD = 0.001;

/** Convert a USD LLM spend into whole credits (rounded up, min 1 for any spend). */
export function usdToCredits(usd: number): number {
  if (usd < 0) throw new RangeError('usd must be >= 0');
  if (usd === 0) return 0;
  return Math.max(1, Math.ceil(usd / AI_CREDIT_USD));
}

/** Credits consumed by an LLM call given token counts and per-Mtok rates. */
export function creditsForLlmUsage(
  inTokens: number,
  outTokens: number,
  inRatePerMTokUsd: number,
  outRatePerMTokUsd: number
): number {
  return usdToCredits(llmCostUsd(inTokens, outTokens, inRatePerMTokUsd, outRatePerMTokUsd));
}

/** Whole minutes consumed by `seconds` of audio (rounded up for rollups). */
export function secondsToMinutes(seconds: number): number {
  if (seconds < 0) throw new RangeError('seconds must be >= 0');
  return Math.ceil(seconds / 60);
}
