import { z } from 'zod';
import { AccuracyMode, SpeechmaticsRegion, TranscriptLatencyMode } from './primitives.js';

/**
 * Admin-managed technical configuration. These are the settings the plan moved
 * out of the user's hands (region, accuracy, latency, models, speaker tuning).
 *
 * A {@link ManagedFieldPolicy} lets an admin either LOCK a value or expose a
 * bounded set the user may pick from on a given plan. Vendor API keys are never
 * part of this contract: they live only in the backend secret store.
 */

/** Policy for a single managed field of value type carried by `schema`. */
function managedField<T extends z.ZodTypeAny>(schema: T) {
  return z.object({
    /** The effective/default value delivered to the client. */
    value: schema,
    /** When true the user cannot change it; UI shows it read-only. */
    locked: z.boolean(),
    /** Optional bounded set the user may choose from when not locked. */
    allowed: z.array(schema).optional(),
  });
}

export const AccuracyFieldPolicy = managedField(AccuracyMode);
export type AccuracyFieldPolicy = z.infer<typeof AccuracyFieldPolicy>;

export const LatencyFieldPolicy = managedField(TranscriptLatencyMode);
export type LatencyFieldPolicy = z.infer<typeof LatencyFieldPolicy>;

export const RegionFieldPolicy = managedField(SpeechmaticsRegion);
export type RegionFieldPolicy = z.infer<typeof RegionFieldPolicy>;

/**
 * The relay-owned Soniox endpoint policy. It is deliberately carried in the
 * signed managed config and relay ticket rather than hard-coded in the proxy:
 * operators can tune latency without exposing a vendor credential or asking
 * every desktop client to update.
 */
export const DEFAULT_SONIOX_ENDPOINTING = {
  // Soniox finalizes pending tokens immediately after a detected endpoint.
  // This is the provider's low-latency live-caption mode. Local-first
  // acoustic attribution owns speaker identity independently, so prompt
  // vendor boundaries no longer trade away stable speaker naming.
  enabled: true,
  latencyAdjustmentLevel: 2,
  sensitivity: 0.3,
  maxDelayMs: 1_500,
} as const;

export const SonioxEndpointing = z
  .object({
    enabled: z.boolean(),
    latencyAdjustmentLevel: z.number().int().min(0).max(3),
    sensitivity: z.number().min(-1).max(1),
    maxDelayMs: z.number().int().min(500).max(3_000),
  })
  .default(DEFAULT_SONIOX_ENDPOINTING);
export type SonioxEndpointing = z.infer<typeof SonioxEndpointing>;

/**
 * The merged, effective managed config delivered to a desktop client via
 * `/me/config`. It is the result of: global app_config <- plan revision <-
 * per-user override. Never contains secrets.
 */
export const EffectiveManagedConfig = z.object({
  region: RegionFieldPolicy,
  liveAccuracy: AccuracyFieldPolicy,
  batchAccuracy: AccuracyFieldPolicy,
  transcriptLatency: LatencyFieldPolicy,
  recapModel: z.string().min(1),
  chatModel: z.string().min(1),
  maxSpeakers: z.number().int().min(2).max(20),
  speakerThreshold: z.number().min(0.6).max(0.95),
  /**
   * Local acoustic-clustering cosine cutoff for the on-device speaker engine.
   * Distinct from the vendor speakerThreshold. Lower = fewer speakers (more
   * merging); higher = more speakers (more splitting).
   */
  acousticMatchThreshold: z.number().min(0.35).max(0.9),
  /**
   * Advance and span of local acoustic contexts. Four seconds is the labelled
   * high-card default: the controlled 2 s A/B retained fewer distinct readers
   * while doing more acoustic work.
   */
  localContextAdvanceMs: z.number().int().min(2_000).max(8_000).default(4_000),
  /**
   * Source of speaker identity (LUM-0073a). `vendor` attributes each
   * transcript final to the cloud ASR vendor's diarization label; `local`
   * attributes to the on-device acoustic pipeline (pyannote-seg + ResNet34),
   * making identity vendor-independent by construction. `local` is the default
   * after the LUM-0074 real-vendor DER gate; `vendor` remains the instant rollback.
   */
  speakerIdentitySource: z.enum(['vendor', 'local']).default('local'),
  /**
   * Soniox-only relay finalization settings. They control stable-final latency,
   * while desktop local-first attribution remains responsible for speaker names.
   */
  sonioxEndpointing: SonioxEndpointing,
  /**
   * Whether Lumen runs automatic post-meeting batch transcription after a
   * recording stops. Default OFF: the live transcript is the final transcript
   * and no extra batch STT cost is incurred. Admin-enable per deployment.
   * Explicit user "re-transcribe at high accuracy" (batchReprocess) is separate.
   */
  postMeetingBatchEnabled: z.boolean().default(false),
});
export type EffectiveManagedConfig = z.infer<typeof EffectiveManagedConfig>;
