import { z } from 'zod';
import { Count, EpochMs } from './primitives.js';

/**
 * Cloud-synced named-speaker profile (LUM-0025 → paid-path correction leg).
 *
 * The user's speaker LABEL GRAPH ("Rahim", "Karim", ...) syncs across devices so
 * a correction made on the desktop names the same person everywhere. The voice
 * EMBEDDING itself stays local to the device for privacy — only `embeddingRef`
 * (an opaque local handle) is carried, never raw biometric data. OCC mirrors
 * the speaker-correction sync: server-owned `revision`, writes declare their
 * `baseRevision`, conflicts return server state instead of clobbering.
 */
export const NamedSpeaker = z.object({
  /** Client-generated stable id (uuid) — the sync key within a user. */
  id: z.string().min(1),
  displayName: z.string().min(1),
  /**
   * Opaque handle to the locally-stored voice embedding. Null when the profile
   * is label-only (named before any voice sample was captured). Never raw audio
   * or vectors — biometric data does not leave the device.
   */
  embeddingRef: z.string().min(1).nullable(),
  createdAt: EpochMs,
  updatedAt: EpochMs,
  /** Device that last wrote this profile (conflict forensics + dedup). */
  deviceId: z.string().min(1),
  /**
   * Server-owned OCC revision; increments on every applied write (stored rows
   * are always ≥1). A conflict response may carry revision 0, meaning "no such
   * row on the server" — the client sent a non-zero baseRevision out of sync.
   */
  revision: z.number().int().nonnegative(),
});
export type NamedSpeaker = z.infer<typeof NamedSpeaker>;

/** A write: the profile content + the revision it was based on (0 = create). */
export const NamedSpeakerWrite = NamedSpeaker.omit({ revision: true }).extend({
  baseRevision: Count,
});
export type NamedSpeakerWrite = z.infer<typeof NamedSpeakerWrite>;

export const NamedSpeakerSyncRequest = z.object({
  speakers: z.array(NamedSpeakerWrite).min(1).max(500),
});
export type NamedSpeakerSyncRequest = z.infer<typeof NamedSpeakerSyncRequest>;

export const NamedSpeakerConflict = z.object({
  id: z.string().min(1),
  server: NamedSpeaker,
});
export type NamedSpeakerConflict = z.infer<typeof NamedSpeakerConflict>;

export const NamedSpeakerSyncResponse = z.object({
  applied: z.array(NamedSpeaker),
  conflicts: z.array(NamedSpeakerConflict),
});
export type NamedSpeakerSyncResponse = z.infer<typeof NamedSpeakerSyncResponse>;

export const NamedSpeakerListResponse = z.object({
  speakers: z.array(NamedSpeaker),
});
export type NamedSpeakerListResponse = z.infer<typeof NamedSpeakerListResponse>;
