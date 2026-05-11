import type { TranscriptSegment } from '../hooks/useTranscript.js';
import type { Sentence } from './transcript.js';

/**
 * Largest timestamp seen in transcript rows (start/end). Used only when decoded
 * `HTMLMediaElement.duration` is unavailable so karaoke still progresses with scrubbing.
 */
export function maxTranscriptSpanMs(segments: TranscriptSegment[]): number {
  let max = 0;
  for (const s of segments) {
    const a = Number(s.start_ms ?? s.startMs ?? 0);
    const b = Number(s.end_ms ?? s.endMs ?? 0);
    if (Number.isFinite(a)) max = Math.max(max, a);
    if (Number.isFinite(b)) max = Math.max(max, b);
  }
  return max;
}

/**
 * Maps file playhead (**ms**) to an index into transcript sentences (render order, length **n**).
 *
 * Prefer **media** duration when the browser reports it; otherwise fall back to the transcript span
 * so highlighting still tracks scrubs in difficult WebViews. Rows receive **equal** time along **D**.
 */
export function computeFilePlaybackKaraokeIndex(
  sentenceCount: number,
  positionMs: number,
  mediaDurationMs: number,
  transcriptFallbackMaxMs: number
): number | null {
  const n = sentenceCount;
  if (n <= 0) return null;
  if (!Number.isFinite(positionMs)) return null;
  if (n === 1) return 0;

  const D =
    mediaDurationMs > 0
      ? mediaDurationMs
      : transcriptFallbackMaxMs > 0
        ? transcriptFallbackMaxMs
        : 1;

  const clamped = Math.min(Math.max(positionMs, 0), D);
  const idx = Math.min(n - 1, Math.floor((n * clamped) / D));
  return Math.max(0, idx);
}

/**
 * Detect the "all sentences share one `startMs`" failure mode (commonly every
 * row is `0` from an older transcript ingest). Callers fall back to an evenly
 * distributed synthetic timeline so karaoke and chapter markers don't collapse
 * onto a single point.
 */
export function needsSyntheticPlaybackTimeline(sentences: Sentence[]): boolean {
  if (sentences.length < 2) return false;
  let nonZero = 0;
  const distinct = new Set<number>();
  for (const s of sentences) {
    if (s.startMs > 0) nonZero++;
    distinct.add(Math.floor(s.startMs));
  }
  return nonZero <= Math.ceil(sentences.length * 0.1) || distinct.size <= 1;
}
