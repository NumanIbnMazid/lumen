import { z } from 'zod';

/**
 * Shared enums and primitive schemas used across plans, entitlements, config,
 * usage, and provider rate cards. Single source of truth for the cloud control
 * plane (apps/api, apps/dashboard, apps/landing) and mirrored into the desktop
 * Rust host so the two never drift.
 */

export const ACCURACY_MODES = ['standard', 'enhanced'] as const;
export const AccuracyMode = z.enum(ACCURACY_MODES);
export type AccuracyMode = z.infer<typeof AccuracyMode>;

export const TRANSCRIPT_LATENCY_MODES = ['speed', 'balanced', 'accuracy'] as const;
export const TranscriptLatencyMode = z.enum(TRANSCRIPT_LATENCY_MODES);
export type TranscriptLatencyMode = z.infer<typeof TranscriptLatencyMode>;

export const BILLING_INTERVALS = ['month', 'year'] as const;
export const BillingInterval = z.enum(BILLING_INTERVALS);
export type BillingInterval = z.infer<typeof BillingInterval>;

/** Current Speechmatics Batch SaaS production regions. */
export const SPEECHMATICS_BATCH_REGIONS = ['eu1', 'eu2', 'us1', 'us2', 'au1'] as const;

/** Backwards-compatible name for the portal/batch region setting. */
export const SPEECHMATICS_REGIONS = SPEECHMATICS_BATCH_REGIONS;

/** Current Speechmatics Realtime SaaS production routing choices. */
export const SPEECHMATICS_REALTIME_REGIONS = ['global', 'eu', 'us'] as const;

/** Current Speechmatics Realtime SaaS production hosts. */
export const SPEECHMATICS_REALTIME_HOSTS = [
  'global.rt.speechmatics.com',
  'eu.rt.speechmatics.com',
  'us.rt.speechmatics.com',
] as const;

const LEGACY_SPEECHMATICS_REGIONS = ['uk'] as const;
const SpeechmaticsRegionInput = z.enum([...SPEECHMATICS_REGIONS, ...LEGACY_SPEECHMATICS_REGIONS]);
export type SpeechmaticsRegion = z.infer<typeof SpeechmaticsRegionInput>;

/**
 * Accept the old `uk` value at the boundary, but emit EU1 so stale
 * configuration heals to a documented batch region. Realtime routing is a
 * separate contract and never interpolates these values into a hostname.
 */
export const SpeechmaticsRegion: z.ZodType<SpeechmaticsRegion> = SpeechmaticsRegionInput.transform(
  (region) => {
    if (region === 'uk') return 'eu1' as const;
    return region;
  }
);

// Provider adapters still accept legacy input while it is being migrated. The
// runtime schema output is always one of SPEECHMATICS_BATCH_REGIONS; its declared
// type remains broad until every stored caller has crossed this migration.

/** A non-negative integer count (minutes, credits, tokens, seconds). */
export const Count = z.number().int().nonnegative();

/** A USD money amount stored as a float with 6dp precision in app code. */
export const UsdAmount = z.number().nonnegative();

/** Epoch milliseconds timestamp. */
export const EpochMs = z.number().int().nonnegative();
