import type { TranscriptSegment } from '../hooks/useTranscript.js';

/** A time window (ms, relative to recording start) to play back for one voice. */
export interface SnippetWindow {
  startMs: number;
  endMs: number;
}

/** Longest single clip we ever hand to the snippet extractor — enough to
 * recognise a voice without decoding a whole monologue. */
const MAX_SNIPPET_MS = 6_000;

/** Wire fields are snake- or camel-case depending on the source (batch vs live). */
function segSpeaker(s: TranscriptSegment): string {
  return s.speaker_id ?? s.speakerId ?? '';
}
function segStart(s: TranscriptSegment): number {
  return Number(s.start_ms ?? s.startMs ?? 0);
}
function segEnd(s: TranscriptSegment): number {
  return Number(s.end_ms ?? s.endMs ?? 0);
}

/**
 * Pick a representative window to play so a user can identify an unnamed voice
 * ("listen before naming", LUM-0034 phase E). Chooses the speaker's **longest**
 * turn — the clearest, most self-contained sample — capped at {@link MAX_SNIPPET_MS}
 * from its start. Returns `null` when the speaker has no timed, positive-length
 * turn (nothing worth playing). Pure — no I/O — so it is unit-testable.
 */
export function snippetWindowForSpeaker(
  segments: readonly TranscriptSegment[],
  speakerId: string
): SnippetWindow | null {
  let best: SnippetWindow | null = null;
  let bestDuration = 0;
  for (const s of segments) {
    if (segSpeaker(s) !== speakerId) continue;
    const startMs = segStart(s);
    const endMs = segEnd(s);
    const duration = endMs - startMs;
    if (duration <= 0) continue;
    if (duration > bestDuration) {
      bestDuration = duration;
      best = { startMs, endMs: Math.min(endMs, startMs + MAX_SNIPPET_MS) };
    }
  }
  return best;
}
