import { z } from 'zod';
import {
  AccuracyFieldPolicy,
  LatencyFieldPolicy,
  RegionFieldPolicy,
  SonioxEndpointing,
} from './config.js';
import { BillingInterval, Count, EpochMs, UsdAmount } from './primitives.js';

/**
 * Per-plan feature toggles. Gating these here (rather than scattering
 * `if (plan === 'pro')` checks) keeps entitlement logic in one place.
 */
export const PlanFeatureFlags = z.object({
  /** In-session AI assistant chat. */
  aiAssistant: z.boolean(),
  /** On-demand high-accuracy batch re-transcription (credit-metered). */
  batchReprocess: z.boolean(),
  /** Cloud sync of meeting metadata/transcripts. */
  cloudSync: z.boolean(),
  /** Export transcripts/summaries. */
  export: z.boolean(),
  /** Team/org admin controls (pooled hours, member management). */
  teamAdmin: z.boolean(),
});
export type PlanFeatureFlags = z.infer<typeof PlanFeatureFlags>;

/** The technical profile a plan permits, embedded in each revision. */
export const PlanTechnicalProfile = z.object({
  region: RegionFieldPolicy,
  liveAccuracy: AccuracyFieldPolicy,
  batchAccuracy: AccuracyFieldPolicy,
  transcriptLatency: LatencyFieldPolicy,
  recapModel: z.string().min(1),
  chatModel: z.string().min(1),
  maxSpeakers: z.number().int().min(2).max(20),
  speakerThreshold: z.number().min(0.6).max(0.95),
  acousticMatchThreshold: z.number().min(0.35).max(0.9),
  localContextAdvanceMs: z.number().int().min(2_000).max(8_000).default(4_000),
  speakerIdentitySource: z.enum(['vendor', 'local']).default('local'),
  sonioxEndpointing: SonioxEndpointing,
  postMeetingBatchEnabled: z.boolean().default(false),
});
export type PlanTechnicalProfile = z.infer<typeof PlanTechnicalProfile>;

/**
 * An IMMUTABLE pricing plan revision. Active subscriptions pin to a revision
 * id, so editing pricing means creating a new revision (never mutating one).
 * This is the mechanism that grandfathers existing users.
 */
export const PlanRevision = z.object({
  id: z.string().min(1),
  planSlug: z.string().min(1),
  /** Monotonic revision number within a plan slug. */
  version: z.number().int().positive(),
  displayName: z.string().min(1),
  priceUsd: UsdAmount,
  billingInterval: BillingInterval,
  /** Included transcription minutes per billing period (0 for trial-style). */
  includedMinutes: Count,
  /** Included AI credits per billing period (chat + recap regen budget). */
  aiCredits: Count,
  /** Price charged per extra hour beyond includedMinutes (0 disables overage). */
  overageUsdPerHour: UsdAmount,
  /** Max simultaneous live sessions for this tenant. */
  concurrencyLimit: z.number().int().positive(),
  features: PlanFeatureFlags,
  technical: PlanTechnicalProfile,
  /** When this revision becomes the default for NEW subscribers. */
  effectiveFrom: EpochMs,
  /** Whether the plan is shown publicly on the landing pricing page. */
  isPublic: z.boolean(),
  /** Paddle Billing price id for checkout (e.g. pri_01…). Managed in the admin dashboard. */
  paddlePriceId: z.string().min(1).nullable().default(null),
});
export type PlanRevision = z.infer<typeof PlanRevision>;
