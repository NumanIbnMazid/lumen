import { z } from 'zod';
import { Count, EpochMs } from './primitives.js';

/**
 * Cloud-synced in-transcript annotation (LUM-0053): comment, highlight, or
 * action item anchored to a transcript range.
 *
 * Anchoring is by transcript SEGMENT ID + word offsets within that segment —
 * never a character index into the rendered document — so an anchor survives
 * re-renders, partial re-attribution, and speaker relabeling (the segment id is
 * stable across those; a char index is not). OCC mirrors the named-speaker
 * sync: server-owned `revision`, writes declare their `baseRevision`, conflicts
 * return server state instead of clobbering.
 */
export const ANNOTATION_KINDS = ['comment', 'highlight', 'action'] as const;
export const AnnotationKind = z.enum(ANNOTATION_KINDS);
export type AnnotationKind = z.infer<typeof AnnotationKind>;

export const AnnotationAnchor = z
  .object({
    /** Stable transcript segment id the range starts in. */
    segmentId: z.string().min(1),
    /** Word offset within the start segment (0 = first word). */
    startWord: z.number().int().nonnegative(),
    /**
     * Segment the range ends in — equal to `segmentId` for single-segment
     * ranges; a later segment for ranges spanning a handoff.
     */
    endSegmentId: z.string().min(1),
    /** Inclusive word offset within the end segment. */
    endWord: z.number().int().nonnegative(),
  })
  .refine(
    (anchor) => anchor.segmentId !== anchor.endSegmentId || anchor.startWord <= anchor.endWord,
    { message: 'single-segment anchor must have startWord <= endWord' }
  );
export type AnnotationAnchor = z.infer<typeof AnnotationAnchor>;

export const TranscriptAnnotation = z.object({
  /** Client-generated stable id (uuid) — the sync key within a user. */
  id: z.string().min(1),
  meetingId: z.string().min(1),
  anchor: AnnotationAnchor,
  kind: AnnotationKind,
  /** Comment/action text. Empty for pure highlights. */
  body: z.string().max(20_000),
  /** Action-item assignee (free-form display name); action kind only. */
  assignee: z.string().min(1).nullable(),
  /** Action-item due, epoch ms; action kind only. */
  dueAt: EpochMs.nullable(),
  /** Set when an action item is resolved; null while open. */
  resolvedAt: EpochMs.nullable(),
  createdAt: EpochMs,
  updatedAt: EpochMs,
  /** Soft delete — tombstoned annotations sync so every device observes it. */
  deletedAt: EpochMs.nullable(),
  /** Device that last wrote this annotation (conflict forensics). */
  deviceId: z.string().min(1),
  /**
   * Server-owned OCC revision; increments on every applied write (stored rows
   * are always ≥1). A conflict response may carry revision 0, meaning "no such
   * row on the server" — the client sent a non-zero baseRevision out of sync.
   */
  revision: z.number().int().nonnegative(),
});
export type TranscriptAnnotation = z.infer<typeof TranscriptAnnotation>;

/** A write: the annotation content + the revision it was based on (0 = create). */
export const TranscriptAnnotationWrite = TranscriptAnnotation.omit({ revision: true }).extend({
  baseRevision: Count,
});
export type TranscriptAnnotationWrite = z.infer<typeof TranscriptAnnotationWrite>;

export const AnnotationSyncRequest = z.object({
  annotations: z.array(TranscriptAnnotationWrite).min(1).max(500),
});
export type AnnotationSyncRequest = z.infer<typeof AnnotationSyncRequest>;

export const AnnotationConflict = z.object({
  id: z.string().min(1),
  server: TranscriptAnnotation,
});
export type AnnotationConflict = z.infer<typeof AnnotationConflict>;

export const AnnotationSyncResponse = z.object({
  applied: z.array(TranscriptAnnotation),
  conflicts: z.array(AnnotationConflict),
});
export type AnnotationSyncResponse = z.infer<typeof AnnotationSyncResponse>;

/**
 * List filters: by meeting for the transcript rail; `kind=action` +
 * `openOnly` across meetings feeds the cross-meeting action-item list
 * (LUM-0053 AC 3, later LUM-0045 chat/search).
 */
export const AnnotationListResponse = z.object({
  annotations: z.array(TranscriptAnnotation),
});
export type AnnotationListResponse = z.infer<typeof AnnotationListResponse>;
