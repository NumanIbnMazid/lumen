/**
 * Cost-of-goods-sold (COGS) math for a single meeting and for LLM calls.
 *
 * All vendor rates are passed in (sourced from ProviderRateCard) so this module
 * stays pure and the authorization path never embeds USD constants.
 */

const SECONDS_PER_HOUR = 3600;
const TOKENS_PER_MILLION = 1_000_000;

/** STT cost for `seconds` of audio billed at `ratePerHourUsd` (per-second, no rounding). */
export function sttCostUsd(seconds: number, ratePerHourUsd: number): number {
  if (seconds < 0 || ratePerHourUsd < 0) throw new RangeError('seconds and rate must be >= 0');
  return (seconds / SECONDS_PER_HOUR) * ratePerHourUsd;
}

/** LLM cost given token counts and per-million-token rates. */
export function llmCostUsd(
  inTokens: number,
  outTokens: number,
  inRatePerMTokUsd: number,
  outRatePerMTokUsd: number
): number {
  if (inTokens < 0 || outTokens < 0) throw new RangeError('tokens must be >= 0');
  return (
    (inTokens / TOKENS_PER_MILLION) * inRatePerMTokUsd +
    (outTokens / TOKENS_PER_MILLION) * outRatePerMTokUsd
  );
}

export interface MeetingCogsInput {
  /** Live streamed seconds (always billed today). */
  liveSeconds: number;
  liveRatePerHourUsd: number;
  /** Batch re-transcription seconds (0 when skipped — the COGS optimization). */
  batchSeconds?: number;
  batchRatePerHourUsd?: number;
  /** Recap LLM token usage for the auto-recap after stop. */
  recapInTokens?: number;
  recapOutTokens?: number;
  recapInRatePerMTokUsd?: number;
  recapOutRatePerMTokUsd?: number;
}

export interface MeetingCogsBreakdown {
  liveSttUsd: number;
  batchSttUsd: number;
  recapUsd: number;
  totalUsd: number;
}

/**
 * Full COGS breakdown for one recorded meeting. Note that auto-running batch on
 * every stop roughly doubles STT cost; callers should pass `batchSeconds: 0`
 * when a good live transcript already exists.
 */
export function estimateMeetingCogs(input: MeetingCogsInput): MeetingCogsBreakdown {
  const liveSttUsd = sttCostUsd(input.liveSeconds, input.liveRatePerHourUsd);
  const batchSttUsd =
    input.batchSeconds && input.batchRatePerHourUsd
      ? sttCostUsd(input.batchSeconds, input.batchRatePerHourUsd)
      : 0;
  const recapUsd =
    input.recapInTokens !== undefined &&
    input.recapOutTokens !== undefined &&
    input.recapInRatePerMTokUsd !== undefined &&
    input.recapOutRatePerMTokUsd !== undefined
      ? llmCostUsd(
          input.recapInTokens,
          input.recapOutTokens,
          input.recapInRatePerMTokUsd,
          input.recapOutRatePerMTokUsd
        )
      : 0;
  return {
    liveSttUsd,
    batchSttUsd,
    recapUsd,
    totalUsd: liveSttUsd + batchSttUsd + recapUsd,
  };
}
