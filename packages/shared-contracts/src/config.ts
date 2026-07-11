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
   * Source of speaker identity (LUM-0073a). `vendor` (default) attributes each
   * transcript final to the cloud ASR vendor's diarization label; `local`
   * attributes to the on-device acoustic pipeline (pyannote-seg + ResNet34),
   * making identity vendor-independent by construction. Flip to `local` per plan
   * only after the DER gate (LUM-0074) passes; defaults to `vendor` for safety.
   */
  speakerIdentitySource: z.enum(['vendor', 'local']).default('vendor'),
  /**
   * Whether Lumen runs automatic post-meeting batch transcription after a
   * recording stops. Default OFF: the live transcript is the final transcript
   * and no extra batch STT cost is incurred. Admin-enable per deployment.
   * Explicit user "re-transcribe at high accuracy" (batchReprocess) is separate.
   */
  postMeetingBatchEnabled: z.boolean().default(false),
});
export type EffectiveManagedConfig = z.infer<typeof EffectiveManagedConfig>;
