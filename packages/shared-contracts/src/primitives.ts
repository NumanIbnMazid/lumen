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

/** Speechmatics realtime/batch regions we mint tokens against. */
export const SPEECHMATICS_REGIONS = ['eu1', 'eu2', 'us1', 'us2', 'uk', 'au1'] as const;
export const SpeechmaticsRegion = z.enum(SPEECHMATICS_REGIONS);
export type SpeechmaticsRegion = z.infer<typeof SpeechmaticsRegion>;

/** A non-negative integer count (minutes, credits, tokens, seconds). */
export const Count = z.number().int().nonnegative();

/** A USD money amount stored as a float with 6dp precision in app code. */
export const UsdAmount = z.number().nonnegative();

/** Epoch milliseconds timestamp. */
export const EpochMs = z.number().int().nonnegative();
