import { z } from 'zod';
import { Count, EpochMs } from './primitives.js';

/**
 * Cloud-synced speaker correction (LUM-0025 → paid-path correction leg).
 *
 * The desktop app records local speaker corrections (rename S2 → "Rahim",
 * negative learning). Syncing them means corrections survive reinstalls and
 * flow to the user's other devices. OCC (optimistic concurrency control)
 * follows the cloud-sync-v2 lessons: every row carries a `revision`; a write
 * declares the `baseRevision` it was made against and conflicts are surfaced
 * with the server state instead of silently clobbering.
 */
export const SpeakerCorrection = z.object({
  /** Client-generated stable id (uuid) — the sync key within a user. */
  id: z.string().min(1),
  meetingId: z.string().min(1),
  /** Desktop-side transcript segment reference this correction applies to. */
  segmentRef: z.string().min(1),
  /** Diarizer label being corrected, e.g. "S2". */
  fromLabel: z.string().min(1),
  /** Display label the user assigned, e.g. "Rahim". */
  toLabel: z.string().min(1),
  /** Link to a named-speaker profile when the correction matched one. */
  namedSpeakerId: z.string().min(1).nullable(),
  correctedAt: EpochMs,
  /** Device that made the correction (conflict forensics + dedup). */
  deviceId: z.string().min(1),
  /**
   * Server-owned OCC revision; increments on every applied write (stored rows
   * are always ≥1). A conflict response may carry revision 0, meaning "no such
   * row on the server" — the client sent a non-zero baseRevision out of sync.
   */
  revision: z.number().int().nonnegative(),
});
export type SpeakerCorrection = z.infer<typeof SpeakerCorrection>;

/** A write: the correction content + the revision it was based on (0 = create). */
export const SpeakerCorrectionWrite = SpeakerCorrection.omit({ revision: true }).extend({
  baseRevision: Count,
});
export type SpeakerCorrectionWrite = z.infer<typeof SpeakerCorrectionWrite>;

export const SpeakerCorrectionSyncRequest = z.object({
  corrections: z.array(SpeakerCorrectionWrite).min(1).max(500),
});
export type SpeakerCorrectionSyncRequest = z.infer<typeof SpeakerCorrectionSyncRequest>;

export const SpeakerCorrectionConflict = z.object({
  id: z.string().min(1),
  /** Current server state the client must rebase onto. */
  server: SpeakerCorrection,
});
export type SpeakerCorrectionConflict = z.infer<typeof SpeakerCorrectionConflict>;

/**
 * Sync result. Non-conflicting writes are always applied (partial success);
 * the HTTP status is 200 when `conflicts` is empty, 409 otherwise.
 */
export const SpeakerCorrectionSyncResponse = z.object({
  applied: z.array(SpeakerCorrection),
  conflicts: z.array(SpeakerCorrectionConflict),
});
export type SpeakerCorrectionSyncResponse = z.infer<typeof SpeakerCorrectionSyncResponse>;

export const SpeakerCorrectionListResponse = z.object({
  corrections: z.array(SpeakerCorrection),
});
export type SpeakerCorrectionListResponse = z.infer<typeof SpeakerCorrectionListResponse>;
