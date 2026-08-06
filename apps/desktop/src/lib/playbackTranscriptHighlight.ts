import type { TranscriptSegment } from '../hooks/useTranscript.js';
import type { Sentence } from './transcript.js';
import { splitOverlongTurnText } from './transcriptTurns.js';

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

/**
 * Closest two markers inside a single turn may sit.
 *
 * The pieces a turn is cut into are ~200 characters — about seven seconds of
 * speech (`LIVE_TURN_MAX_CHARS`) — and a pip every seven seconds is neither
 * aimable nor readable. Twenty seconds still cuts an hour-long turn into ~180
 * places to jump to, which is more than a meeting of ordinary turns has.
 */
const TURN_INTERIOR_MIN_GAP_MS = 20_000;

function shortLabel(text: string): string {
  const trimmed = text.replace(/\s+/g, ' ').trim();
  if (trimmed.length <= CHAPTER_LABEL_MAX) return trimmed;
  return `${trimmed.slice(0, CHAPTER_LABEL_MAX - 1)}…`;
}

/**
 * Markers for one turn: its start, plus interior points when it runs long
 * enough to need them.
 *
 * A turn ends only when somebody else starts talking (LUM-0207), so a lecture,
 * a webinar, a dictation or a one-sided call is ONE row spanning the whole
 * recording. One marker per row then meant one marker for the file, the strip
 * disappeared below two markers, and there was no way to navigate an hour of
 * audio from the transcript at all.
 *
 * Grouping keeps no per-segment timing inside a row — it appends the text and
 * moves `endMs` — so the interior is interpolated over the turn's own real
 * `[startMs, boundMs]` by character offset. That is honest here in a way it is
 * not across a file: one person talking continuously holds a near-constant
 * rate, and both ends of the turn are real timestamps rather than fractions of
 * the bar, so a pip lands close to the words its tooltip previews.
 *
 * The text is cut by {@link splitOverlongTurnText}, which only ever cuts at
 * terminal punctuation, so every label starts at the start of a sentence — and
 * a stretch the recogniser never punctuated comes back whole and keeps its one
 * marker. Cutting mid-clause was rejected for rows and is no more attractive
 * for a preview a listener aims at.
 */
function markersWithinTurn(
  sentence: Sentence,
  sentenceIndex: number,
  startMs: number,
  boundMs: number,
  gapMs: number
): ChapterMarker[] {
  const text = (sentence.text ?? '').trim();
  const head: ChapterMarker = { ms: startMs, label: shortLabel(text), sentenceIndex };

  const span = boundMs - startMs;
  if (!Number.isFinite(span) || span <= gapMs) return [head];

  const chunks = splitOverlongTurnText(text);
  const totalChars = chunks.reduce((sum, c) => sum + c.length, 0);
  if (chunks.length < 2 || totalChars <= 0) return [head];

  const out: ChapterMarker[] = [];
  let consumed = 0;
  let lastMs = Number.NEGATIVE_INFINITY;
  for (const chunk of chunks) {
    // The first chunk consumes nothing yet, so it lands exactly on the turn's
    // real start — the one interior position we never have to interpolate.
    const ms = startMs + Math.round((consumed / totalChars) * span);
    consumed += chunk.length;
    if (out.length > 0 && ms - lastMs < gapMs) continue;
    lastMs = ms;
    out.push({ ms, label: shortLabel(chunk), sentenceIndex });
  }
  return out.length > 1 ? out : [head];
}

/**
 * Build chapter markers for the playback seek bar — **at least one per
 * sentence**, and more inside a sentence that runs long.
 *
 * Long sessions historically clustered every marker at the start of the bar
 * because we capped collection at the first N sentences chronologically — the
 * "real timestamps" heuristic then happily declared the truncated set usable.
 *
 * This implementation walks every sentence and either:
 *   - uses its real `startMs` when timestamps are usable (covering ≥ 60% of
 *     the audio, with enough distinct values for the number of rows), plus
 *     {@link markersWithinTurn} points across a turn too long to navigate from
 *     its start alone, or
 *   - lays the marker at `i / N * dur` along the audio when timestamps are
 *     degenerate or only cover a small leading window.
 *
 * The output is in audio order, and each marker carries the index of the
 * sentence it came from — several markers share that index when a turn was
 * long enough to be marked inside.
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
  let maxValidEndMs = 0;
  const distinct = new Set<number>();
  for (const s of sentences) {
    const ms = Math.floor(s.startMs);
    if (!Number.isFinite(ms) || ms < 0 || ms > dur) continue;
    validCount += 1;
    if (ms > maxValidMs) maxValidMs = ms;
    const endMs = Math.floor(s.endMs);
    if (Number.isFinite(endMs) && endMs <= dur && endMs > maxValidEndMs) maxValidEndMs = endMs;
    distinct.add(ms);
  }
  const realUsable =
    // Four distinct starts is a fair smell test for a transcript with rows to
    // spare and a hard floor for one that has not got four. Since LUM-0207 a
    // single-speaker recording is exactly one row and a mostly-monologue
    // session two or three, and those fell through to the evenly-spaced path
    // below with their timestamps perfectly good: for three rows starting at
    // 0:00, 35:00 and 50:00 the pips sat at 1/6, 1/2 and 5/6 of the bar, so one
    // labelled "0:00 — Welcome everyone" seeked ten minutes in.
    distinct.size >= Math.min(4, sentences.length) &&
    // Reach used to be judged from starts alone. The one row of a lecture
    // starts at 0, which reads as "these timestamps cover none of the audio"
    // while that row's end covers all of it.
    Math.max(maxValidMs, maxValidEndMs) >= dur * 0.6 &&
    validCount >= Math.ceil(sentences.length * 0.5) &&
    // `needsSyntheticPlaybackTimeline` is a proportion test, and proportions
    // stop meaning anything at two rows: its "almost every start is zero" rule
    // is `nonZero <= ceil(n * 0.1)`, which for n = 2 is `1 <= 1` — true for the
    // ordinary transcript whose first row starts at 0:00 and whose second
    // starts forty minutes later. A lecture plus one audience question is
    // exactly that shape, and it is the shape this whole function was changed
    // for: it got two pips at 15:00 and 45:00, both wrong, and no interior
    // ones. Below four rows, require instead that every row start differs,
    // which with the reach test above is the same guarantee the proportion was
    // reaching for.
    (sentences.length >= 4
      ? !needsSyntheticPlaybackTimeline(sentences)
      : distinct.size === sentences.length);

  const n = sentences.length;
  const stride = n > CHAPTER_MARKER_HARD_CAP ? Math.ceil(n / CHAPTER_MARKER_HARD_CAP) : 1;

  if (realUsable) {
    // Walk in chronological order so adjacent markers also sit adjacent on the
    // bar — the natural input order of `sentences` may not be guaranteed if
    // the ingestion ever reorders.
    const indices = sentences
      .map((_, i) => i)
      .sort((a, b) => (sentences[a]?.startMs ?? 0) - (sentences[b]?.startMs ?? 0));
    // Interior pips are extra, so widen their spacing to whatever is left of
    // the hard cap rather than letting the list overrun and be clipped —
    // clipping a chronological list is what put every pip at the start of the
    // bar in the first place.
    const interiorGapMs = Math.max(
      TURN_INTERIOR_MIN_GAP_MS,
      dur / Math.max(1, CHAPTER_MARKER_HARD_CAP - Math.ceil(indices.length / stride))
    );
    const real: ChapterMarker[] = [];
    let lastEmittedMs = -1;
    for (let k = 0; k < indices.length; k += stride) {
      const i = indices[k];
      if (i === undefined) continue;
      const s = sentences[i];
      if (!s) continue;
      const ms = Math.floor(s.startMs);
      if (!Number.isFinite(ms) || ms < 0 || ms > dur) continue;
      // End this turn's interior at the next turn's own pip. Overlapping
      // utterances are normal on Speechmatics, and a pip from the row above
      // sitting past the row below's start reads as the strip being out of
      // order.
      const nextI = indices[k + stride];
      const nextStartMs = nextI === undefined ? dur : Math.floor(sentences[nextI]?.startMs ?? dur);
      const endMs = Math.floor(s.endMs);
      const turnEndMs = Number.isFinite(endMs) && endMs > ms ? endMs : ms;
      const bound = Math.min(dur, turnEndMs, Number.isFinite(nextStartMs) ? nextStartMs : dur);
      for (const marker of markersWithinTurn(s, i, ms, bound, interiorGapMs)) {
        // Skip back-to-back duplicates so we don't stack multiple ticks at the
        // same audio position (clicks would land on whichever paints last).
        if (marker.ms === lastEmittedMs) continue;
        lastEmittedMs = marker.ms;
        real.push(marker);
      }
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
