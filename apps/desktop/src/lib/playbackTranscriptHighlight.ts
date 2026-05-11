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

/** Chapter marker emitted onto the playback seek bar. */
export interface ChapterMarker {
  /** Audio position the marker corresponds to, **ms** since the start of the recording. */
  ms: number;
  /** Short preview text shown in tooltip / aria-label so each marker is meaningful. */
  label: string;
  /** Index of the sentence this marker corresponds to (for keying / debugging). */
  sentenceIndex: number;
}

/**
 * Hard ceiling on emitted markers — only triggers on pathological transcripts
 * (10k+ sentences). For normal sessions we render one marker per sentence.
 */
export const CHAPTER_MARKER_HARD_CAP = 1000;
/** Tooltip preview length (chars) for each marker. */
const CHAPTER_LABEL_MAX = 80;

function shortLabel(text: string): string {
  const trimmed = text.replace(/\s+/g, ' ').trim();
  if (trimmed.length <= CHAPTER_LABEL_MAX) return trimmed;
  return `${trimmed.slice(0, CHAPTER_LABEL_MAX - 1)}…`;
}

/**
 * Build chapter markers for the playback seek bar — **one per sentence**.
 *
 * Long sessions historically clustered every marker at the start of the bar
 * because we capped collection at the first N sentences chronologically — the
 * "real timestamps" heuristic then happily declared the truncated set usable.
 *
 * This implementation walks every sentence and either:
 *   - uses its real `startMs` when timestamps are usable (covering ≥ 60% of
 *     the audio with at least 4 distinct values), or
 *   - lays the marker at `i / N * dur` along the audio when timestamps are
 *     degenerate or only cover a small leading window.
 *
 * The output preserves sentence order so the i-th marker always corresponds
 * to the i-th sentence in `sentences` (whose text becomes the label).
 */
export function buildChapterMarkers(
  sentences: Sentence[],
  audioDurationMs: number
): ChapterMarker[] {
  const dur = audioDurationMs;
  if (!Number.isFinite(dur) || dur <= 0) return [];
  if (sentences.length === 0) return [];

  // Decide whether real timestamps are trustworthy across the bar.
  let validCount = 0;
  let maxValidMs = 0;
  const distinct = new Set<number>();
  for (const s of sentences) {
    const ms = Math.floor(s.startMs);
    if (!Number.isFinite(ms) || ms < 0 || ms > dur) continue;
    validCount += 1;
    if (ms > maxValidMs) maxValidMs = ms;
    distinct.add(ms);
  }
  const realUsable =
    distinct.size >= 4 &&
    maxValidMs >= dur * 0.6 &&
    validCount >= Math.ceil(sentences.length * 0.5) &&
    !needsSyntheticPlaybackTimeline(sentences);

  const n = sentences.length;
  const stride = n > CHAPTER_MARKER_HARD_CAP ? Math.ceil(n / CHAPTER_MARKER_HARD_CAP) : 1;

  if (realUsable) {
    // Walk in chronological order so adjacent markers also sit adjacent on the
    // bar — the natural input order of `sentences` may not be guaranteed if
    // the ingestion ever reorders.
    const indices = sentences
      .map((_, i) => i)
      .sort((a, b) => (sentences[a]?.startMs ?? 0) - (sentences[b]?.startMs ?? 0));
    const real: ChapterMarker[] = [];
    let lastEmittedMs = -1;
    for (let k = 0; k < indices.length; k += stride) {
      const i = indices[k];
      if (i === undefined) continue;
      const s = sentences[i];
      if (!s) continue;
      const ms = Math.floor(s.startMs);
      if (!Number.isFinite(ms) || ms < 0 || ms > dur) continue;
      // Skip back-to-back duplicates so we don't stack multiple ticks at the
      // same audio position (clicks would land on whichever paints last).
      if (ms === lastEmittedMs) continue;
      lastEmittedMs = ms;
      real.push({ ms, label: shortLabel(s.text ?? ''), sentenceIndex: i });
    }
    if (real.length >= 2) return real;
    // Otherwise fall through to synthetic so the bar still shows pips.
  }

  if (n < 2) return [];
  const synthetic: ChapterMarker[] = [];
  for (let i = 0; i < n; i += stride) {
    const s = sentences[i];
    if (!s) continue;
    const ms = Math.max(0, Math.min(dur, Math.floor(((i + 0.5) / n) * dur)));
    synthetic.push({ ms, label: shortLabel(s.text ?? ''), sentenceIndex: i });
  }
  return synthetic;
}
