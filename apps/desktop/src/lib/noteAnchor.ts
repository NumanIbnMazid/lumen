/**
 * Resolve the `timestampMs` a margin note should be anchored to (LUM-0096 #3).
 *
 * `private_note.timestamp_ms` is semantically an **offset into the recording**
 * (milliseconds from the start), not a wall-clock time — the DB even orders
 * notes by it (`ORDER BY timestamp_ms, created_at`) and future jump-to-note /
 * export / seek features treat it as an in-recording position.
 *
 * - While the session is LIVE, `elapsedMs` is the correct offset → anchor there.
 * - After the recording has ended, there is no meaningful playback position for
 *   a note typed "now", so it must NOT be stamped with `Date.now()` (~1.7e12) —
 *   that value is ~54,000 years past the end of any recording, which corrupts
 *   ordering and would send a jump-to-note seek far past the media duration.
 *   Post-recording notes carry the explicit "no anchor" sentinel `0`.
 *
 * `0` (not `null`) is used because the `private_note.timestamp_ms` column is
 * `NOT NULL` across the local SQLite schema and the Turso sync contract; `0`
 * means "start / no specific position" and is safe for every existing consumer.
 */
export const NOTE_ANCHOR_NONE = 0;

export function resolveNoteAnchorMs(isLive: boolean, elapsedMs: number): number {
  if (!isLive) return NOTE_ANCHOR_NONE;
  if (!Number.isFinite(elapsedMs) || elapsedMs < 0) return NOTE_ANCHOR_NONE;
  return Math.floor(elapsedMs);
}
