import type { CSSProperties } from 'react';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { resolveTailViewState, tailPrefixCount } from './transcriptTailView.js';
import { SENTENCE_END, opensNewTurn } from './transcriptTurns.js';

export interface Sentence {
  /** First segment's id — stable React key. */
  id: string;
  speakerId: string | null;
  startMs: number;
  endMs: number;
  text: string;
  speakerUpdatedAt: number | null;
  speakerUpdateReason: string | null;
  /** True once the sentence ended on . ! or ? — useful for fade/typing UI. */
  isComplete: boolean;
  /**
   * True when the row above belongs to the same speaker, so this row is a
   * continuation of their turn rather than a new one.
   *
   * Derived from a *pair* of rows and applied after grouping, deliberately.
   * Computing it inside grouping fights the incremental path, which resumes at
   * a sentence boundary with no previous row in hand and so cannot tell —
   * the two paths then disagree on the first rebuilt row (LUM-0207).
   */
  continuesSpeaker?: boolean;
}

/**
 * `speaker_update_reason` values the engine writes when it AUTOMATICALLY heals a
 * mislabeled row — a vendor re-label that acoustic recognition corrected, or a
 * cluster consolidation (LUM-0101 G1/G2). Deliberately an allowlist (not a
 * denylist of `manual_*`): a manual rename/assign/merge the user performed
 * themselves is not a surprise to reveal, so it must NEVER trigger the
 * "auto-corrected" affordance — only the engine's own silent swaps do.
 * Mirrors the reason strings in `speaker_engine/mod.rs` + `live_transcript_buffer.rs`.
 */
export const AUTO_HEAL_REASONS: ReadonlySet<string> = new Set([
  'acoustic_relabel_heal',
  'voice_library_wire_redirect',
  'voice_library_overlap_redirect',
  'print_overlap_consolidation',
  // The commonest one, and it was missing. In a session with no enrolled voice
  // profiles — the default — none of the four above ever fires, so the marker
  // this whole affordance exists for never appeared. The rolling local-window
  // path corrects a row's speaker as later evidence arrives, and it used to
  // write `local_first_window` for that as well as for a row's *first*
  // attribution. One name for two events meant either marking ordinary
  // attribution as a correction or marking nothing; the buffer now separates
  // them (`LOCAL_FIRST_RELABEL` in live_transcript_buffer.rs).
  'local_first_relabel',
]);

/**
 * True when this sentence's speaker was changed by the engine's automatic heal
 * (not by a manual user correction) — drives the subtle "auto-corrected" marker
 * so the otherwise-silent live relabel is legible (the owner's #1 confusion:
 * a row labelled wrong that later corrects itself).
 */
export function isAutoHealedSentence(sentence: {
  speakerUpdateReason: string | null;
}): boolean {
  const reason = sentence.speakerUpdateReason;
  return reason != null && AUTO_HEAL_REASONS.has(reason);
}

/**
 * Build a display sentence list with the in-flight partial on the bottom row.
 * Finals are append-only; a continuation contributes only its uncommitted
 * suffix (see {@link resolveTailViewState}).
 */
export function mergePartialIntoSentences(
  finalSentences: Sentence[],
  partial: TranscriptSegment | null
): Sentence[] {
  if (!partial) return finalSentences;
  const tail = resolveTailViewState(finalSentences, partial);
  if (tail.kind === 'none') return finalSentences;
  const prefix = finalSentences.slice(0, tailPrefixCount(finalSentences, tail));
  return [...prefix, tail.sentence];
}

/**
 * Append a batch of newly-arrived final segments onto a pre-grouped sentence
 * list without rebuilding the whole array. Used on the live-caption hot
 * path: when `transcript-segment` lands a single new final (the common case
 * ~1 Hz during recording) this stays O(1), versus `groupIntoSentences`'s
 * O(N) walk over the full transcript every time.
 *
 * Continuation rules mirror {@link groupIntoSentences} so the result is
 * byte-identical to a full re-group: if the last existing sentence is
 * incomplete AND the first new segment carries the same speaker, the new
 * segment is concatenated into it; otherwise the new segment opens a fresh
 * sentence. Subsequent new segments follow the same rules among themselves.
 */
export function appendSegmentsToSentences(
  prevSentences: Sentence[],
  newSegments: TranscriptSegment[]
): Sentence[] {
  if (newSegments.length === 0) return prevSentences;
  // Shallow-clone so the returned array has a fresh reference for React
  // change detection. The last sentence is potentially mutated below
  // (concatenation), so we also clone that object.
  const out = prevSentences.slice();
  let current: Sentence | null = out.length > 0 ? (out[out.length - 1] ?? null) : null;

  for (const seg of newSegments) {
    const text = seg.text.trim();
    if (!text) continue;
    const speakerId = seg.speaker_id ?? seg.speakerId ?? null;
    const startMs = Number(seg.start_ms ?? seg.startMs ?? 0);
    const endMs = Number(seg.end_ms ?? seg.endMs ?? startMs);
    const startMsSafe = Number.isFinite(startMs) ? startMs : 0;
    const endMsSafe = Number.isFinite(endMs) ? endMs : startMsSafe;

    const shouldStartNew = opensNewTurn(current, speakerId, startMsSafe);

    if (shouldStartNew) {
      current = {
        id: seg.id,
        speakerId,
        startMs: startMsSafe,
        endMs: endMsSafe,
        text,
        speakerUpdatedAt: seg.speaker_updated_at ?? null,
        speakerUpdateReason: seg.speaker_update_reason ?? null,
        isComplete: SENTENCE_END.test(text),
      };
      out.push(current);
    } else {
      // current is non-null when shouldStartNew is false. The tail object is
      // referentially shared with `prevSentences`; clone before mutating so we
      // do not retroactively edit the caller's previous-render snapshot.
      const tailIdx = out.length - 1;
      const c = { ...(current as Sentence) };
      const sep = /[.,!?:;]$/.test(c.text) ? ' ' : ' ';
      c.text = `${c.text}${sep}${text}`;
      c.endMs = endMsSafe;
      const segUpdatedAt = seg.speaker_updated_at ?? null;
      if (segUpdatedAt && (!c.speakerUpdatedAt || segUpdatedAt >= c.speakerUpdatedAt)) {
        c.speakerUpdatedAt = segUpdatedAt;
        c.speakerUpdateReason = seg.speaker_update_reason ?? c.speakerUpdateReason;
      }
      c.isComplete = SENTENCE_END.test(text);
      out[tailIdx] = c;
      current = c;
    }
  }

  return out;
}

/**
 * Where each grouped sentence starts in the segment array it came from.
 *
 * Regrouping a whole meeting because one row healed is what made a corrected
 * speaker re-render every caption on screen (LUM-0191). Knowing which segment
 * opened each sentence lets a caller keep every sentence before the change and
 * regroup only from the one that contains it — and that is safe precisely
 * because a sentence *starts* a turn, so grouping from its first segment with
 * no prior context reproduces exactly what a full pass would have built.
 */
export interface GroupedSentences {
  sentences: Sentence[];
  /** `firstSegmentIndex[i]` is where `sentences[i]` began. Same length. */
  firstSegmentIndex: number[];
}

/** {@link groupIntoSentences}, also reporting where each sentence began. */
/**
 * @param establishedBreaks segment indices that already started a row on screen.
 *
 * A break, once drawn, is sticky (LUM-0202). Without this, words that arrived
 * before the speaker engine resolved a voice opened their own row — null is not
 * the previous row's speaker — and were then merged away the moment attribution
 * assigned them that same speaker, moving text somebody was reading up a line.
 * Both decisions are individually right; recomputing boundaries from what is
 * known *now* is what lets something learned late rewrite the past.
 *
 * The cost is at most one extra row per unattributed run, because consecutive
 * unattributed segments already share a row: `opensNewTurn` compares null to
 * null and finds no change.
 */
export function groupIntoSentencesWithSpans(
  segments: TranscriptSegment[],
  establishedBreaks?: ReadonlySet<number>
): GroupedSentences {
  const sentences: Sentence[] = [];
  const firstSegmentIndex: number[] = [];
  let current: Sentence | null = null;

  for (let index = 0; index < segments.length; index++) {
    const seg = segments[index];
    if (!seg) continue;
    const text = seg.text.trim();
    if (!text) continue;
    const speakerId = seg.speaker_id ?? seg.speakerId ?? null;
    const startMs = Number(seg.start_ms ?? seg.startMs ?? 0);
    const endMs = Number(seg.end_ms ?? seg.endMs ?? startMs);
    const startMsSafe = Number.isFinite(startMs) ? startMs : 0;
    const endMsSafe = Number.isFinite(endMs) ? endMs : startMsSafe;

    // Read from the pushed list rather than `current`: the branch below narrows
    // `current`, and the last pushed sentence is the same row.
    const openRow = sentences.length > 0 ? sentences[sentences.length - 1] : undefined;
    const hadOpenRow: boolean = openRow !== undefined;
    const openSpeakerId: string | null = openRow?.speakerId ?? null;
    if (establishedBreaks?.has(index) || opensNewTurn(current, speakerId, startMsSafe)) {
      // A row that opens while the speaker is unchanged opened because the
      // previous one grew too long, so it is the same turn continuing and it
      // carries that turn's speaker. Without this, a length split landing on an
      // unattributed segment produced an "Unknown speaker" row in the middle of
      // somebody's sentence — measured on the AMI meeting slice, it was the one
      // such row left after LUM-0205 folded the other 27 away (LUM-0206).
      const continuesTurn: boolean =
        hadOpenRow && (speakerId === null || openSpeakerId === speakerId);
      const rowSpeakerId: string | null = continuesTurn ? openSpeakerId : speakerId;
      current = {
        id: seg.id,
        speakerId: rowSpeakerId,
        startMs: startMsSafe,
        endMs: endMsSafe,
        text,
        speakerUpdatedAt: seg.speaker_updated_at ?? null,
        speakerUpdateReason: seg.speaker_update_reason ?? null,
        isComplete: SENTENCE_END.test(text),
      };
      sentences.push(current);
      firstSegmentIndex.push(index);
    } else {
      const c = current as Sentence;
      c.text = `${c.text} ${text}`;
      c.endMs = endMsSafe;
      const segUpdatedAt = seg.speaker_updated_at ?? null;
      if (segUpdatedAt && (!c.speakerUpdatedAt || segUpdatedAt >= c.speakerUpdatedAt)) {
        c.speakerUpdatedAt = segUpdatedAt;
        c.speakerUpdateReason = seg.speaker_update_reason ?? c.speakerUpdateReason;
      }
      c.isComplete = SENTENCE_END.test(text);
    }
  }

  return { sentences, firstSegmentIndex };
}

/**
 * Group raw vendor finals into bounded speaker turns.
 *
 * A new sentence starts when:
 *   1. the speaker changes,
 *   2. the same speaker resumes after a real pause, OR
 *   3. a long paragraph reaches a natural punctuation boundary.
 *
 * The function preserves the order and timestamps of the input segments;
 * each sentence's id is its first segment's id so React keys stay stable
 * even as later chunks are appended.
 */
export function groupIntoSentences(segments: TranscriptSegment[]): Sentence[] {
  // Delegates rather than re-implements. This was a second near-identical copy
  // of the same loop, which is how the live view and the committed transcript
  // drifted apart in the first place (LUM-0191). One implementation, one rule.
  return groupIntoSentencesWithSpans(segments).sentences;
}

/**
 * Gives point-like `[t,t]` segments a nonzero span so containment matches real playback ticks.
 */
const PLAYBACK_UTTERANCE_MIN_SPAN_MS = 50;

/** How to break ties when `tMs` falls inside multiple sentences’ time windows (common ASR overlap). */
export type SentenceHighlightOverlap = 'earliest-contained' | 'latest-contained';

/**
 * Sentence whose `[start,end]` window contains `tMs`. When several overlap, either the
 * **earliest**-started (live/Echo: avoid advancing before the prior utterance’s audio ends in data)
 * or **latest**-started (file playback: follow the line currently being spoken).
 */
function indexOfContainedUtterance(
  sentences: Sentence[],
  tMs: number,
  overlap: SentenceHighlightOverlap
): number | null {
  let bestIdx: number | null = null;
  let bestStart =
    overlap === 'latest-contained' ? Number.NEGATIVE_INFINITY : Number.POSITIVE_INFINITY;

  for (let i = 0; i < sentences.length; i++) {
    const s = sentences[i];
    if (!s) continue;
    const start = s.startMs;
    const end = Math.max(s.endMs, start + PLAYBACK_UTTERANCE_MIN_SPAN_MS);
    if (tMs < start || tMs > end) continue;

    if (overlap === 'latest-contained') {
      if (bestIdx === null || start > bestStart) {
        bestStart = start;
        bestIdx = i;
      } else if (start === bestStart && bestIdx !== null && i < bestIdx) {
        bestIdx = i;
      }
    } else if (start < bestStart || (start === bestStart && (bestIdx === null || i < bestIdx))) {
      bestStart = start;
      bestIdx = i;
    }
  }
  return bestIdx;
}

/**
 * Among sentences with `startMs <= tMs`, pick the **largest** `startMs` (most recently begun).
 * When many lines share the same `startMs` (missing ASR times often collapse to 0), keep the
 * **earliest** index — binary search used to return the **last** matching index and froze the glow
 * on the final row for the whole playback.
 */
function indexOfLatestStartNotAfter(sentences: Sentence[], tMs: number): number | null {
  let bestIdx: number | null = null;
  let bestStart = Number.NEGATIVE_INFINITY;

  for (let i = 0; i < sentences.length; i++) {
    const s = sentences[i];
    if (!s || s.startMs > tMs) continue;
    if (s.startMs > bestStart) {
      bestStart = s.startMs;
      bestIdx = i;
    } else if (s.startMs === bestStart && bestIdx !== null && i < bestIdx) {
      bestIdx = i;
    }
  }
  return bestIdx;
}

/**
 * Index of the sentence aligned with playback time `tMs`:
 *
 * - Prefer an utterance whose `[startMs, endMs]` window **contains** `tMs`. When Speechmatics
 *   (and similar backends) emits **overlapping** utterances, this avoids advancing the highlight
 *   to the next line as soon as its `start_ms` ticks, while the previous line's audio End is
 *   still playing.
 *
 * - If none contain `tMs`: use the latest `startMs` still ≤ `tMs`, breaking ties on **earliest**
 *   transcript row (handles duplicate / zero `start_ms` without sticking on the last line).
 */
export function sentenceIndexAtPlayhead(
  sentences: Sentence[],
  tMs: number,
  overlap: SentenceHighlightOverlap = 'earliest-contained'
): number | null {
  if (sentences.length === 0 || !Number.isFinite(tMs)) return null;

  const contained = indexOfContainedUtterance(sentences, tMs, overlap);
  if (contained !== null) return contained;

  const byStart = indexOfLatestStartNotAfter(sentences, tMs);
  if (byStart !== null) return byStart;

  const first = sentences[0];
  // Batch timestamps often skip leading silence; WAV playback still starts at t=0 until first words.
  // Without this, no segment has startMs <= playhead and karaoke never appears at the start.
  if (first !== undefined && tMs >= 0 && tMs < first.startMs) {
    return 0;
  }

  return null;
}

/**
 * Highlight index for discrete jumps (recap citations, `?t=` deep links).
 *
 * Uses the same **contained** + `latest-contained` overlap rules as file karaoke so
 * overlapping ASR rows still match playback. When `tMs` falls in a **gap** between
 * windows, {@link sentenceIndexAtPlayhead} falls back to the latest row that *started*
 * before `tMs`, which pins the glow on the **previous** line when the citation ms sits
 * just before the next `startMs` (rounding / segment vs sentence grouping). Here we
 * prefer the **earliest** sentence with `startMs >= tMs` instead; if none (t past the
 * tail), the last row is used.
 */
export function sentenceIndexAtRecapJump(sentences: Sentence[], tMs: number): number | null {
  if (sentences.length === 0 || !Number.isFinite(tMs)) return null;

  const contained = indexOfContainedUtterance(sentences, tMs, 'latest-contained');
  if (contained !== null) return contained;

  let bestIdx: number | null = null;
  let bestStart = Number.POSITIVE_INFINITY;
  for (let i = 0; i < sentences.length; i++) {
    const s = sentences[i];
    if (!s || s.startMs < tMs) continue;
    if (
      bestIdx === null ||
      s.startMs < bestStart ||
      (s.startMs === bestStart && bestIdx !== null && i < bestIdx)
    ) {
      bestStart = s.startMs;
      bestIdx = i;
    }
  }
  if (bestIdx !== null) return bestIdx;
  return sentences.length - 1;
}

/**
 * Theme-aware diarization colors (`themes.css`: `--lumen-speaker-line-*` / `--lumen-speaker-label-*`).
 * Palette slots are evenly spaced on the hue wheel; stride is coprime with size so the first
 * speakers in a meeting land on maximally different hues instead of adjacent pastels.
 */
export const SPEAKER_PALETTE_SIZE = 30;
/** Coprime with {@link SPEAKER_PALETTE_SIZE} — each new speaker jumps ~132° on the wheel. */
export const SPEAKER_PALETTE_STRIDE = 11;

export function speakerPaletteSlot(meetingSpeakerIndex: number): number {
  const idx =
    ((meetingSpeakerIndex % SPEAKER_PALETTE_SIZE) + SPEAKER_PALETTE_SIZE) % SPEAKER_PALETTE_SIZE;
  return (idx * SPEAKER_PALETTE_STRIDE) % SPEAKER_PALETTE_SIZE;
}

export interface SpeakerChrome {
  lineStyle: CSSProperties;
  labelStyle: CSSProperties;
}

export function speakerColor(speakerId: string | null, speakerOrder: string[]): SpeakerChrome {
  if (!speakerId) {
    return {
      lineStyle: { color: 'var(--lumen-text-primary)' },
      labelStyle: { color: 'var(--lumen-text-secondary)' },
    };
  }
  const idxFromOrder = speakerOrder.indexOf(speakerId);
  const idx =
    idxFromOrder >= 0
      ? idxFromOrder
      : Array.from(speakerId).reduce((acc, ch) => acc + ch.charCodeAt(0), 0);
  const i = speakerPaletteSlot(idx);
  return {
    lineStyle: { color: `var(--lumen-speaker-line-${i})` },
    labelStyle: { color: `var(--lumen-speaker-label-${i})` },
  };
}

/** Distinct speaker ids in the order they first appear — drives palette index. */
export function speakerOrder(sentences: Sentence[]): string[] {
  // O(N) with a Set instead of the prior O(N·K) `Array.includes` scan — on
  // a long meeting (`N ≈ thousands`, `K ≈ unique speakers`) this used to
  // dominate the hot-path memo whenever finals changed.
  const seen = new Set<string>();
  const order: string[] = [];
  for (const s of sentences) {
    const sid = s.speakerId;
    if (!sid || seen.has(sid)) continue;
    seen.add(sid);
    order.push(sid);
  }
  return order;
}

/**
 * Mark rows whose speaker is unchanged from the row above.
 *
 * Where the text breaks and where the speaker header repeats were the same
 * decision, and they should not be: one person talking for a minute rendered as
 * several rows each stamped with their name and avatar, which reads as several
 * turns (LUM-0207). The break still happens — an unbounded row is the wall of
 * text LUM-0203 was about — but the renderer can now tell a continuation from a
 * new turn and show the identity only once.
 *
 * Pure, and applied to the display list rather than during grouping, so the
 * incremental grouper's output is untouched and its equivalence with a full
 * regroup still holds.
 */
export function markSpeakerContinuations(sentences: Sentence[]): Sentence[] {
  let changed = false;
  const marked = sentences.map((sentence, index) => {
    const previous = index > 0 ? sentences[index - 1] : null;
    // An unattributed row never continues anybody: saying it does would assert
    // an identity nothing established.
    const continues =
      !!previous && sentence.speakerId !== null && previous.speakerId === sentence.speakerId;
    if (continues === !!sentence.continuesSpeaker) return sentence;
    changed = true;
    return continues
      ? { ...sentence, continuesSpeaker: true }
      : { ...sentence, continuesSpeaker: false };
  });
  return changed ? marked : sentences;
}
