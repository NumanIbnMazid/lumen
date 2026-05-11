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
}

/** How many marker ticks we aim to render on the bar. Kept low so each tick is visually distinct. */
export const CHAPTER_MARKER_TARGET = 12;
/** Soft cap for sessions where we accept real timestamps but want to downsample. */
export const CHAPTER_MARKER_MAX = 16;
/** Tooltip preview length (chars) for each marker. */
const CHAPTER_LABEL_MAX = 80;

function shortLabel(text: string): string {
  const trimmed = text.replace(/\s+/g, ' ').trim();
  if (trimmed.length <= CHAPTER_LABEL_MAX) return trimmed;
  return `${trimmed.slice(0, CHAPTER_LABEL_MAX - 1)}…`;
}

/**
 * Build chapter markers for the playback seek bar.
 *
 * Long sessions historically clustered every marker at the start of the bar
 * because we capped collection at the first N sentences chronologically — the
 * "real timestamps" heuristic then happily declared the truncated set usable.
 * This implementation gathers **every** valid timestamp first, then either:
 *
 *   - downsamples real timestamps evenly when they cover the audio plausibly, or
 *   - lays markers evenly across the audio when timestamps are degenerate or
 *     only cover a small leading window.
 *
 * Markers always carry a short label so hovering reveals which sentence the
 * tick represents — useful when timestamps are synthetic.
 */
export function buildChapterMarkers(
  sentences: Sentence[],
  audioDurationMs: number
): ChapterMarker[] {
  const dur = audioDurationMs;
  if (!Number.isFinite(dur) || dur <= 0) return [];
  if (sentences.length === 0) return [];

  type Entry = { ms: number; idx: number };
  const valid: Entry[] = [];
  for (let i = 0; i < sentences.length; i++) {
    const s = sentences[i];
    if (!s) continue;
    const ms = Math.floor(s.startMs);
    if (!Number.isFinite(ms) || ms < 0 || ms > dur) continue;
    valid.push({ ms, idx: i });
  }
  valid.sort((a, b) => a.ms - b.ms);
  const uniq: Entry[] = [];
  for (const e of valid) {
    const tail = uniq.length > 0 ? uniq[uniq.length - 1] : null;
    if (!tail || tail.ms !== e.ms) uniq.push(e);
  }

  const first = uniq[0];
  const last = uniq[uniq.length - 1];
  // We trust real timestamps only when they cover most of the audio. Requiring
  // the latest one to reach ≥ 60% of `dur` prevents the "first-N-sentences
  // cluster at the start of a long bar" bug — the previous heuristic only
  // looked at `span >= dur*0.3` which truncated collections also satisfied.
  const realUsable =
    uniq.length >= 4 &&
    !!first &&
    !!last &&
    last.ms >= dur * 0.6 &&
    !needsSyntheticPlaybackTimeline(sentences);

  if (realUsable) {
    if (uniq.length <= CHAPTER_MARKER_MAX) {
      return uniq.map((e) => ({
        ms: e.ms,
        label: shortLabel(sentences[e.idx]?.text ?? ''),
      }));
    }
    // Downsample evenly along the sorted unique set.
    const out: ChapterMarker[] = [];
    const step = uniq.length / CHAPTER_MARKER_TARGET;
    const seen = new Set<number>();
    for (let i = 0; i < CHAPTER_MARKER_TARGET; i++) {
      const pickIdx = Math.min(uniq.length - 1, Math.floor(i * step + step / 2));
      const e = uniq[pickIdx];
      if (!e || seen.has(e.ms)) continue;
      seen.add(e.ms);
      out.push({ ms: e.ms, label: shortLabel(sentences[e.idx]?.text ?? '') });
    }
    return out;
  }

  const count = Math.min(sentences.length, CHAPTER_MARKER_TARGET);
  if (count < 2) return [];
  const out: ChapterMarker[] = [];
  for (let i = 1; i <= count; i++) {
    // Skip endpoints (0 and dur) — the slider already conveys them.
    const ms = Math.max(0, Math.min(dur, Math.floor((i / (count + 1)) * dur)));
    const sentenceIdx = Math.min(
      sentences.length - 1,
      Math.floor((i - 1) * (sentences.length / count))
    );
    out.push({ ms, label: shortLabel(sentences[sentenceIdx]?.text ?? '') });
  }
  return out;
}
