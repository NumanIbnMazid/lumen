import type { CSSProperties } from 'react';
import type { TranscriptSegment } from '../hooks/useTranscript.js';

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
}

const SENTENCE_END = /[.!?](?:["'”’])?\s*$/;

/**
 * Merge an in-flight transcript partial into a pre-grouped sentence list
 * using exactly the same continuation rules as {@link groupIntoSentences},
 * so the partial **stays on the line it will end up on** once the matching
 * final commits.
 *
 * Without this, the partial would render as its own row (last appended
 * "sentence") and then visibly jump up into the prior incomplete sentence
 * the moment the final landed — that's the "ABC jumps back, DEF appears
 * below, then DEF also jumps" pattern the user sees.
 *
 * Continuation rule (mirrors {@link groupIntoSentences}):
 *   - if the last existing sentence has the same speaker AND is incomplete
 *     (no terminal `. ! ?`), append the partial text into it (same id, same
 *     React key, no remount);
 *   - otherwise, render the partial as a new tail row keyed by the partial
 *     segment's stable id.
 *
 * Speaker inheritance also matches the live partial code path: an explicit
 * `speaker_id` wins; otherwise we walk back from the last labelled sentence.
 */
export function mergePartialIntoSentences(
  finalSentences: Sentence[],
  partial: TranscriptSegment | null
): Sentence[] {
  if (!partial) return finalSentences;
  const text = partial.text.trim();
  if (!text) return finalSentences;

  let speakerId = partial.speaker_id ?? partial.speakerId ?? null;
  if (!speakerId) {
    for (let i = finalSentences.length - 1; i >= 0; i--) {
      const sid = finalSentences[i]?.speakerId ?? null;
      if (sid) {
        speakerId = sid;
        break;
      }
    }
  }

  const startMsRaw = Number(partial.start_ms ?? partial.startMs ?? 0);
  const endMsRaw = Number(partial.end_ms ?? partial.endMs ?? startMsRaw);
  const startMs = Number.isFinite(startMsRaw) ? startMsRaw : 0;
  const endMs = Number.isFinite(endMsRaw) ? endMsRaw : startMs;

  const last = finalSentences[finalSentences.length - 1];
  if (last && last.speakerId === speakerId && !last.isComplete) {
    return [
      ...finalSentences.slice(0, -1),
      {
        ...last,
        text: `${last.text} ${text}`,
        endMs: endMs > last.endMs ? endMs : last.endMs,
        // The partial can land on a complete or incomplete clause — propagate
        // that so the next partial/final follows the same merge rule.
        isComplete: SENTENCE_END.test(text),
      },
    ];
  }

  return [
    ...finalSentences,
    {
      id: partial.id,
      speakerId,
      startMs,
      endMs,
      text,
      speakerUpdatedAt: partial.speaker_updated_at ?? null,
      speakerUpdateReason: partial.speaker_update_reason ?? null,
      isComplete: SENTENCE_END.test(text),
    },
  ];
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

    const shouldStartNew = !current || current.speakerId !== speakerId || current.isComplete;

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
 * Group raw whisper chunks into spoken sentences.
 *
 * A new sentence starts when:
 *   1. the previous one already ended (. ! ?), OR
 *   2. the speaker changed.
 *
 * The function preserves the order and timestamps of the input segments;
 * each sentence's id is its first segment's id so React keys stay stable
 * even as later chunks are appended.
 */
export function groupIntoSentences(segments: TranscriptSegment[]): Sentence[] {
  const sentences: Sentence[] = [];
  let current: Sentence | null = null;

  for (const seg of segments) {
    const text = seg.text.trim();
    if (!text) continue;
    const speakerId = seg.speaker_id ?? seg.speakerId ?? null;
    const startMs = Number(seg.start_ms ?? seg.startMs ?? 0);
    const endMs = Number(seg.end_ms ?? seg.endMs ?? startMs);
    const startMsSafe = Number.isFinite(startMs) ? startMs : 0;
    const endMsSafe = Number.isFinite(endMs) ? endMs : startMsSafe;

    const shouldStartNew = !current || current.speakerId !== speakerId || current.isComplete;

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
      sentences.push(current);
    } else {
      // current is non-null here because shouldStartNew is false.
      const c = current as Sentence;
      const sep = /[.,!?:;]$/.test(c.text) ? ' ' : ' ';
      c.text = `${c.text}${sep}${text}`;
      c.endMs = endMsSafe;
      const segUpdatedAt = seg.speaker_updated_at ?? null;
      if (segUpdatedAt && (!c.speakerUpdatedAt || segUpdatedAt >= c.speakerUpdatedAt)) {
        c.speakerUpdatedAt = segUpdatedAt;
        c.speakerUpdateReason = seg.speaker_update_reason ?? c.speakerUpdateReason;
      }
      c.isComplete = SENTENCE_END.test(text);
    }
  }

  return sentences;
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
 * Replaces Tailwind pastels that were only legible on dark backgrounds.
 */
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
  const i = idx % 30;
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
