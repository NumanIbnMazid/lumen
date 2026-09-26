/**
 * Helpers for the incremental transcript-fetch protocol used by
 * `useTranscript` on long live recordings.
 *
 * Why this exists: during recording the safety-net poll used to call
 * `get_transcript_segments` (full-table read under the global DB mutex)
 * every 500 ms per window. With Pulse + transcript overlay + main window
 * that meant 3 windows × 2/s = ~6 full reads/sec, each holding the same
 * `Mutex<Connection>` that Speechmatics needed to flush new rows on
 * Windows. The pipeline starved.
 *
 * The new protocol is:
 *
 *   1. On mount, fetch the full snapshot once.
 *   2. Update an in-memory **cursor** (the highest `created_at` /
 *      `speaker_updated_at` seen so far).
 *   3. Every poll, ask Rust for rows newer than the cursor. Steady-state
 *      payload is 0–2 rows; the DB lock hold time drops from O(N) to
 *      O(new). Speaker changes flow through the same channel because the
 *      backend includes rows whose `speaker_updated_at > cursor`.
 *
 * The helpers in this module are pure so they can be unit-tested without
 * mounting React or Tauri. The hook composes them with `useState` /
 * `useRef`.
 */

import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { sourceSpeakerId } from './sourceAttribution.js';
import { normalizePresentation, presentationsEqual } from './transcriptPresentation.js';
import { backendTurnKey } from './transcriptTurns.js';

/**
 * Normalises a transcript segment received from Rust into the canonical
 * `snake_case` shape the rest of the app uses. Mirrors the normalisation
 * `useTranscript` performs inline so callers (and tests) get the same
 * payloads.
 */
export function normalizeSegment(segment: TranscriptSegment): TranscriptSegment {
  const a = Number(segment.start_ms);
  const b = Number(segment.startMs);
  const aOk = Number.isFinite(a) && a >= 0;
  const bOk = Number.isFinite(b) && b >= 0;
  const startMs =
    aOk && bOk
      ? a === 0 && b > 0
        ? b
        : b === 0 && a > 0
          ? a
          : Math.max(a, b)
      : aOk
        ? a
        : bOk
          ? b
          : 0;
  const c = Number(segment.end_ms);
  const d = Number(segment.endMs);
  const cOk = Number.isFinite(c) && c >= 0;
  const dOk = Number.isFinite(d) && d >= 0;
  const endMs =
    cOk && dOk
      ? c === 0 && d > 0
        ? d
        : d === 0 && c > 0
          ? c
          : Math.max(c, d)
      : cOk
        ? c
        : dOk
          ? d
          : 0;
  const snakeMid = segment.meeting_id ?? '';
  const camelMid = segment.meetingId ?? '';
  const meetingId = snakeMid.length > 0 ? snakeMid : camelMid;
  const turnKey = backendTurnKey(segment);
  return {
    ...segment,
    ...(segment.presentation !== undefined
      ? { presentation: normalizePresentation(segment.presentation, segment.text) }
      : {}),
    meeting_id: meetingId,
    start_ms: startMs,
    end_ms: endMs,
    speaker_id: sourceSpeakerId(segment),
    ...(segment.speakerId !== undefined ? { speakerId: sourceSpeakerId(segment) } : {}),
    speaker_updated_at: segment.speaker_updated_at ?? segment.speakerUpdatedAt ?? null,
    speaker_update_reason: segment.speaker_update_reason ?? segment.speakerUpdateReason ?? null,
    created_at: segment.created_at ?? segment.createdAt ?? 0,
    turn_key: turnKey,
    turnKey,
    language: segment.language ?? null,
  };
}

/**
 * Pulls the larger of `created_at` and `speaker_updated_at` off a single
 * normalised row, returning `0` when neither is set. Used to keep the
 * cursor monotonic.
 */
export function rowCursorMs(row: TranscriptSegment): number {
  const created = Number((row as { created_at?: number }).created_at ?? 0);
  const speaker = Number(row.speaker_updated_at ?? 0);
  const a = Number.isFinite(created) ? created : 0;
  const b = Number.isFinite(speaker) ? speaker : 0;
  return Math.max(a, b);
}

/**
 * Returns the highest cursor value across an array of rows. Safe on an
 * empty array (returns `0`).
 */
export function highestCursorMs(rows: TranscriptSegment[]): number {
  let max = 0;
  for (const r of rows) {
    const c = rowCursorMs(r);
    if (c > max) max = c;
  }
  return max;
}

/**
 * Merges a delta batch into the existing transcript list.
 *
 * - New IDs are inserted chronologically, including late boundary children.
 * - Existing IDs are **patched in place** (used when only `speaker_id` /
 *   `speaker_updated_at` changed but the row is otherwise unchanged).
 * - Returns the **same array reference** when nothing actually changed,
 *   so React's referential equality short-circuits unnecessary renders.
 */
export function mergeTranscriptDelta(
  previous: TranscriptSegment[],
  delta: TranscriptSegment[]
): TranscriptSegment[] {
  if (delta.length === 0) return previous;
  let next: TranscriptSegment[] | null = null;
  const byId = new Map<string, number>();
  for (let i = 0; i < previous.length; i++) {
    const row = previous[i];
    if (row) byId.set(row.id, i);
  }
  for (const row of delta) {
    if (!row || !row.id) continue;
    const idx = byId.get(row.id);
    if (idx === undefined) {
      if (!next) next = previous.slice();
      next.push(row);
      byId.set(row.id, next.length - 1);
    } else {
      const cur = (next ?? previous)[idx];
      if (cur && (rowCursorMs(cur) > rowCursorMs(row) || segmentsEqual(cur, row))) continue;
      if (!next) next = previous.slice();
      next[idx] = row;
    }
  }
  return next ? next.sort((a, b) => a.start_ms - b.start_ms) : previous;
}

/**
 * Build the next `segments` array for a `transcript-partial` event.
 *
 * Always removes any prior in-flight partial (matched by `partialId`)
 * and re-appends the latest payload. A missing speaker remains missing: the
 * previous final is not evidence for who owns a new in-flight turn.
 *
 * Exposed as a pure helper because the live transcription path's
 * "no speaker bubble flicker" behaviour is delicate enough to warrant
 * direct unit coverage.
 */
export function applyPartialUpdate(
  prev: TranscriptSegment[],
  payload: TranscriptSegment,
  partialId: string
): TranscriptSegment[] {
  const stable = prev.filter((s) => s.id !== partialId);
  const explicitSpeakerId = explicitPartialSpeakerId(payload);
  const attributed: TranscriptSegment = {
    ...payload,
    id: partialId,
    speaker_id: explicitSpeakerId,
    speakerId: explicitSpeakerId,
  };
  return [...stable, attributed];
}

/** A partial has an owner only when the backend explicitly supplied one. */
export function explicitPartialSpeakerId(payload: TranscriptSegment): string | null {
  return payload.speaker_id ?? payload.speakerId ?? null;
}

/**
 * A keyed final replaces only the hypothesis for the same backend turn.
 * Keyless legacy/ambiguous hypotheses keep their compatibility behavior and
 * clear on the first final because no truthful correlation is available.
 */
export function shouldClearPartialForFinal(
  partial: TranscriptSegment | null,
  finalSegment: TranscriptSegment
): boolean {
  if (!partial) return false;
  const partialTurnKey = backendTurnKey(partial);
  const finalTurnKey = backendTurnKey(finalSegment);
  if (partialTurnKey === null) return true;
  return finalTurnKey !== null && partialTurnKey === finalTurnKey;
}

/**
 * Strict field-wise comparison used to detect "row changed" during a
 * delta merge. Mirrors the in-line check `useTranscript` used to do, but
 * exposed for tests.
 */
export function segmentsEqual(a: TranscriptSegment, b: TranscriptSegment): boolean {
  return (
    a.id === b.id &&
    a.meeting_id === b.meeting_id &&
    a.start_ms === b.start_ms &&
    a.end_ms === b.end_ms &&
    a.text === b.text &&
    a.language === b.language &&
    presentationsEqual(a.presentation, b.presentation) &&
    backendTurnKey(a) === backendTurnKey(b) &&
    (a.speaker_id ?? null) === (b.speaker_id ?? null) &&
    (a.speaker_updated_at ?? null) === (b.speaker_updated_at ?? null) &&
    (a.speaker_update_reason ?? null) === (b.speaker_update_reason ?? null)
  );
}
