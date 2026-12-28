import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { sourceAttributionBoundary, sourceFragmentKey } from './sourceAttribution.js';
import type { Sentence } from './transcript.js';
import {
  SENTENCE_END,
  type TurnBoundaryRow,
  backendTurnKey,
  opensNewTurn,
} from './transcriptTurns.js';

export type TailViewState =
  | { kind: 'none' }
  | {
      kind: 'append';
      sentence: Sentence;
      /**
       * Legacy compatibility flag. New tail states never hide committed finals;
       * a vendor final is append-only even when its punctuation is incomplete.
       */
      hideTrailingFinal?: boolean;
      /** Text of the trailing final — used to render only an uncommitted suffix. */
      trailingFinalText?: string;
      /** Committed text kept inside the stable active-turn row. */
      committedPrefixText?: string;
    };

function partialExplicitSpeaker(partial: TranscriptSegment): string | null {
  const sid = partial.speaker_id ?? partial.speakerId ?? null;
  return sid?.trim() ? sid : null;
}

/** Whether this keyed turn already finalized before a newer membership. */
function finalsAdvancedPastTurnKey(finalSentences: Sentence[], turnKey: string): boolean {
  let lastMatch = -1;
  for (let index = finalSentences.length - 1; index >= 0; index--) {
    if (backendTurnKey(finalSentences[index]) === turnKey) {
      lastMatch = index;
      break;
    }
  }
  return lastMatch >= 0 && lastMatch < finalSentences.length - 1;
}

/**
 * True when a *different* speaker has finalized at least one sentence after
 * `speakerId`'s last sentence in this list. Used to drop stale partial echoes
 * (common when Speechmatics keeps streaming speaker A with `start_ms: 0` while
 * speaker B's finals have already landed).
 */
function finalsAdvancedPastSpeaker(finalSentences: Sentence[], speakerId: string): boolean {
  let lastIdx = -1;
  for (let i = finalSentences.length - 1; i >= 0; i--) {
    if (finalSentences[i]?.speakerId === speakerId) {
      lastIdx = i;
      break;
    }
  }
  if (lastIdx < 0) return false;
  for (let i = lastIdx + 1; i < finalSentences.length; i++) {
    const row = finalSentences[i];
    if (!row?.speakerId || row.speakerId === speakerId) continue;
    return true;
  }
  return false;
}

/** Return only text that has not already been committed in the last final row. */
export function livePartialDisplayText(
  trailingFinalText: string | null,
  partialText: string
): string {
  const next = partialText.trim();
  if (!trailingFinalText) return next;
  const prev = trailingFinalText.trim();
  if (!prev) return next;
  if (next.slice(0, prev.length).toLocaleLowerCase() === prev.toLocaleLowerCase()) {
    return next.slice(prev.length).trim();
  }
  if (next.localeCompare(prev, undefined, { sensitivity: 'base' }) === 0) return '';
  // Some vendors send only the newest suffix rather than a cumulative snapshot.
  return next;
}

function joinTurnText(prefix: string, suffix: string, partialText: string): string {
  const left = prefix.trim();
  const right = suffix.trim();
  if (!left) return right;
  if (!right) return left;
  // A cumulative snapshot supplies its own boundary, even inside a word.
  const raw = partialText.trim();
  const boundary = raw.length - right.length;
  if (boundary > 0 && raw.endsWith(right)) {
    const prefixEnd = raw.slice(0, boundary).trimEnd().length;
    return left + raw.slice(prefixEnd);
  }
  // A suffix-only event may start with a dependent vowel sign or continue
  // a Bengali conjunct after a hasanta.
  if (/^[\p{M}\u200c\u200d]/u.test(right) || /\u09cd[\u200c\u200d]?$/u.test(left)) {
    return left + right;
  }
  return `${left} ${right}`;
}

/**
 * Leaves every row exactly where it is. Kept as the place the display-time fold
 * used to happen, because the reason it stopped is the whole point.
 *
 * It used to find a short run of rows the reader sees no name on, sitting between
 * two confirmed turns, and resolve it: **relabel** the run to the surrounding
 * speaker when the row above had finished a sentence, or **merge** the run and
 * the turn after it into the row above when it had not. The intent was real — an
 * unresolved word receives no later correction event once the acoustic window
 * has passed it, so without healing it read `Identifying…` forever (LUM-0134,
 * LUM-0205).
 *
 * Both actions assert an identity the engine never asserted. Relabelling says so
 * literally, by writing the neighbour's id onto the row; merging says the same
 * thing by putting the words inside the neighbour's row, where they are read
 * under the neighbour's name. Measured on the three committed vendor captures
 * while this code was live: the fold renamed A's 96.3-98.4 s interjection to
 * "Speaker 2" on soniox and elevenlabs, where the vendor final carries
 * `speaker_id = null` on all three vendors and the engine had asserted nothing at
 * all; on speechmatics its merge branch put the same words back inside B's row
 * wholesale, ten rows at a time. It also undid between half and five sixths of
 * the honesty grouping had just produced (rows carrying no speaker 10 → 5, 4 → 1,
 * 12 → 2 as the fold ran) and it manufactured adjacent rows under one name
 * (0 → 6 on soniox, 1 → 9 on elevenlabs), which is LUM-0207 by a second route.
 *
 * What replaces it is not a weaker version of it. The decision moved one layer
 * down, to where the evidence is: `resolveTurnIdentities` in `transcriptTurns.ts`
 * asks the same two-sided question this fold asked — is the *same* speaker named
 * on both sides of the hole? — but asks it of the vendor **finals**, before any
 * row is drawn, and answers it by leaving the hole inside that speaker's turn
 * rather than by renaming a row afterwards. So a hole one speaker's own talk
 * surrounds never becomes a separate row in the first place, and nothing has to
 * be taken back.
 *
 * That leaves this function with only the runs grouping deliberately refused to
 * resolve: a hole at a seam, where the engine named different people either side
 * of it. Adjacency cannot settle those — that is what "different people either
 * side" means — so the honest rendering is a row that claims nobody, and this
 * function's whole remaining job is not to put a name on it. Measured after the
 * grouping change, on every frame of all three captures: the input array is
 * returned unchanged, 0 rows relabelled, 0 rows merged away.
 *
 * **It is therefore dead weight at its two call sites** (`LiveTranscript.tsx:365`
 * and `LiveTranscriptPartialLayer.tsx:138`, plus `realVendorReflow.ts:103`).
 * Removing them is those files' owners' change, not this one's. The parameter is
 * kept and ignored rather than dropped, so the call sites still compile and the
 * removal can be one commit that reads clearly.
 *
 * A row reading "Unknown speaker" until the meeting ends is the residue, and it
 * is real: worst 100.1 s on speechmatics, 83.8 s on elevenlabs, on rows the
 * engine never attributed. It belongs to the promotion path
 * (`live_transcript_buffer.rs`), not to a display fold, and pretending otherwise
 * by writing a neighbour's name over it is what this function was doing.
 */
export function coalesceTrailingProvisionalTurn(
  sentences: Sentence[],
  _isProvisionalSpeaker: (speakerId: string | null) => boolean
): Sentence[] {
  return sentences;
}

/** Full text for the one stable active row: committed prefix + mutable suffix. */
export function liveTurnDisplayText(committedPrefix: string, partialText: string): string {
  return joinTurnText(
    committedPrefix,
    livePartialDisplayText(committedPrefix, partialText),
    partialText
  );
}

/**
 * Derive how the in-flight partial should render **without** rebuilding the
 * full merged sentence array on every partial tick.
 *
 * Live captions always use `append`: the tail row stays at the bottom and
 * never rewrites or hides committed finals. A continuation renders only its
 * uncommitted suffix in that mutable tail.
 */
export function resolveTailViewState(
  finalSentences: Sentence[],
  partial: TranscriptSegment | null
): TailViewState {
  if (!partial) return { kind: 'none' };
  const text = partial.text.trim();
  if (!text) return { kind: 'none' };

  const explicitSpeaker = partialExplicitSpeaker(partial);
  let speakerId = explicitSpeaker;

  const startMsRaw = Number(partial.start_ms ?? partial.startMs ?? 0);
  const endMsRaw = Number(partial.end_ms ?? partial.endMs ?? startMsRaw);
  const startMs = Number.isFinite(startMsRaw) ? startMsRaw : 0;
  const endMs = Number.isFinite(endMsRaw) ? endMsRaw : startMs;

  const last = finalSentences[finalSentences.length - 1];

  const partialTurnKey = backendTurnKey(partial);
  const lastTurnKey = backendTurnKey(last);
  if (partialTurnKey !== null || lastTurnKey !== null) {
    if (partialTurnKey !== null && finalsAdvancedPastTurnKey(finalSentences, partialTurnKey)) {
      return { kind: 'none' };
    }
    if (last && partialTurnKey !== null && partialTurnKey === lastTurnKey) {
      if (sourceAttributionBoundary(last, partial)) {
        if (endMs > 0 && endMs <= last.endMs) return { kind: 'none' };
        return sourceBoundaryTail(finalSentences, partial, startMs, endMs);
      }
      const suffix = partialSuffix(finalSentences, partial);
      if (!suffix) return { kind: 'none' };
      return keyedActiveTurn(last, partial, endMs, suffix);
    }
    // A keyless partial beside keyed finals is the deliberately ambiguous
    // ElevenLabs lane. It stays neutral and separate; the current row's owner
    // is not evidence for it.
    const speakerId = partialTurnKey === null ? null : explicitSpeaker;
    return appendedTailRow(partial, speakerId, startMs, endMs, partialTurnKey);
  }

  if (last && sourceAttributionBoundary(last, partial)) {
    if (endMs > 0 && endMs <= last.endMs) return { kind: 'none' };
    return sourceBoundaryTail(finalSentences, partial, startMs, endMs);
  }

  if (last?.speakerId && explicitSpeaker && explicitSpeaker !== last.speakerId) {
    if (!last.isComplete) {
      // Speaker B started while speaker A's final lacks punctuation. A is still
      // committed history; append B without removing or moving A's row.
      return {
        kind: 'append',
        sentence: {
          id: partial.id,
          turnKey: null,
          speakerId: explicitSpeaker,
          startMs,
          endMs,
          text,
          speakerUpdatedAt: partial.speaker_updated_at ?? null,
          speakerUpdateReason: partial.speaker_update_reason ?? null,
          isComplete: SENTENCE_END.test(text),
        },
      };
    }

    const partialStart = startMs;
    const lastEnd = last.endMs;
    // Partial overlaps the current speaker's last final window — stale echo.
    if (partialStart > 0 && lastEnd > 0 && partialStart < lastEnd) {
      return { kind: 'none' };
    }
    // Partial starts after the latest final — speaker returning mid-meeting.
    if (partialStart > 0 && lastEnd > 0 && partialStart >= lastEnd) {
      speakerId = explicitSpeaker;
    } else if (finalsAdvancedPastSpeaker(finalSentences, explicitSpeaker)) {
      // `start_ms: 0` partial for speaker A while B (or others) already have
      // newer finals — keeps A's old line glued to the bottom forever.
      return { kind: 'none' };
    } else {
      // New speaker turn (e.g. B's first words with vendor `start_ms: 0`).
      speakerId = explicitSpeaker;
    }
  }

  const continuesLastUtterance =
    !!last && !last.isComplete && !!speakerId && last.speakerId === speakerId;

  const trailingFinalText = continuesLastUtterance ? last.text : undefined;
  const displayText = livePartialDisplayText(trailingFinalText ?? null, text);
  if (!displayText) return { kind: 'none' };

  return {
    kind: 'append',
    ...(trailingFinalText !== undefined ? { trailingFinalText } : {}),
    sentence: {
      id: partial.id,
      turnKey: null,
      speakerId,
      startMs: continuesLastUtterance ? last.startMs : startMs,
      endMs: continuesLastUtterance ? Math.max(last.endMs, endMs) : endMs,
      text: displayText,
      speakerUpdatedAt: partial.speaker_updated_at ?? null,
      speakerUpdateReason: partial.speaker_update_reason ?? null,
      isComplete: SENTENCE_END.test(displayText),
    },
  };
}

/** The active-turn row rendered unchanged — no in-flight text to add yet. */
function activeTurnOnly(last: Sentence): TailViewState {
  return {
    kind: 'append',
    hideTrailingFinal: true,
    committedPrefixText: last.text,
    sentence: last,
  };
}

/** A vendor may repeat the whole backend turn after its view has split. */
function partialSuffix(finals: Sentence[], partial: TranscriptSegment): string {
  const last = finals.at(-1);
  if (!last) return partial.text.trim();
  const key = backendTurnKey(partial);
  let prefix = last.text;
  if (key !== null) {
    let first = finals.length - 1;
    while (first > 0 && backendTurnKey(finals[first - 1]) === key) first--;
    prefix = finals
      .slice(first)
      .map((row) => row.text)
      .join(' ');
  }
  const text = partial.text.trim();
  const suffix = livePartialDisplayText(prefix, text);
  return suffix !== text ? suffix : livePartialDisplayText(last.text, text);
}

function sourceBoundaryTail(
  finals: Sentence[],
  partial: TranscriptSegment,
  startMs: number,
  endMs: number
): TailViewState {
  const key = backendTurnKey(partial);
  const suffix = partialSuffix(finals, partial);
  if (!suffix) return { kind: 'none' };
  return appendedTailRow(
    { ...partial, text: suffix },
    partialExplicitSpeaker(partial),
    startMs,
    endMs,
    key,
    key !== null ? sourceFragmentKey(key, partial.id) : undefined
  );
}

/** Current-format partial extending the one immutable backend turn. */
function keyedActiveTurn(
  last: Sentence,
  partial: TranscriptSegment,
  endMs: number,
  suffix: string
): TailViewState {
  const explicitSpeaker = partialExplicitSpeaker(partial);
  const turnKey = backendTurnKey(last);
  if (last.ownershipSpans) {
    return appendedTailRow(
      { ...partial, text: suffix },
      explicitSpeaker,
      Math.max(last.endMs, partial.start_ms),
      endMs,
      turnKey,
      `${last.id}::partial`
    );
  }
  return {
    kind: 'append',
    hideTrailingFinal: true,
    committedPrefixText: last.text,
    sentence: {
      ...last,
      id: last.id,
      turnKey,
      speakerId: explicitSpeaker ?? last.speakerId,
      endMs: Math.max(last.endMs, endMs),
      text: joinTurnText(last.text, suffix, partial.text),
      speakerUpdatedAt:
        partial.speaker_updated_at ?? partial.speakerUpdatedAt ?? last.speakerUpdatedAt,
      speakerUpdateReason:
        partial.speaker_update_reason ?? partial.speakerUpdateReason ?? last.speakerUpdateReason,
      isComplete: false,
    },
  };
}

/**
 * During recording, keep a keyed partial in the row with that same immutable
 * membership. A different key opens a separate row, and a keyless ambiguous
 * partial beside keyed finals stays neutral instead of inheriting a speaker.
 * The older speaker-based lane below is used only when both sides are keyless.
 *
 * `commitBoundary` is the row the **commit** path will judge this speech
 * against, when that is not the row on screen. It exists because the live panes
 * used to render a folded list, in which an unattributed hole and the turn after
 * it had been merged into the row above, while grouping ran on the raw finals
 * and never saw that fold. Judging the boundary against the merged row
 * reintroduced exactly the reflow this module exists to remove, because the
 * merged text clears `LIVE_TURN_MAX_CHARS` (see `transcriptTurns.ts`) while the
 * raw final it will be appended to does not. Nothing merges any more
 * (`coalesceTrailingProvisionalTurn` returns its input), so on today's code the
 * two rows are the same row and this parameter changes nothing; it is kept
 * because the callers pass it and because "the row on screen" and "the row the
 * commit path judges against" are still two different ideas.
 */
export function resolveLiveTurnViewState(
  finalSentences: Sentence[],
  partial: TranscriptSegment | null,
  commitBoundary?: TurnBoundaryRow | null
): TailViewState {
  const last = finalSentences[finalSentences.length - 1];
  if (!last) return resolveTailViewState(finalSentences, partial);

  if (!partial || !partial.text.trim()) {
    return activeTurnOnly(last);
  }

  const explicitSpeaker = partialExplicitSpeaker(partial);
  const startMsRaw = Number(partial.start_ms ?? partial.startMs ?? 0);
  const endMsRaw = Number(partial.end_ms ?? partial.endMs ?? startMsRaw);
  const startMs = Number.isFinite(startMsRaw) ? startMsRaw : 0;
  const endMs = Number.isFinite(endMsRaw) ? endMsRaw : startMs;

  const partialTurnKey = backendTurnKey(partial);
  const lastTurnKey = backendTurnKey(last);
  if (partialTurnKey !== null || lastTurnKey !== null) {
    if (partialTurnKey !== null && finalsAdvancedPastTurnKey(finalSentences, partialTurnKey)) {
      return activeTurnOnly(last);
    }
    if (partialTurnKey !== null && partialTurnKey === lastTurnKey) {
      if (endMs > 0 && last.endMs > 0 && endMs <= last.endMs) {
        return activeTurnOnly(last);
      }
      if (sourceAttributionBoundary(last, partial)) {
        return sourceBoundaryTail(finalSentences, partial, startMs, endMs);
      }
      const suffix = partialSuffix(finalSentences, partial);
      return suffix ? keyedActiveTurn(last, partial, endMs, suffix) : activeTurnOnly(last);
    }
    return appendedTailRow(
      partial,
      partialTurnKey === null ? null : explicitSpeaker,
      startMs,
      endMs,
      partialTurnKey
    );
  }

  if (sourceAttributionBoundary(last, partial)) {
    if (endMs > 0 && endMs <= last.endMs) return activeTurnOnly(last);
    const tail = sourceBoundaryTail(finalSentences, partial, startMs, endMs);
    return tail.kind === 'none' ? activeTurnOnly(last) : tail;
  }

  // A vendor that keeps re-emitting an old speaker's hypothesis with no timing,
  // after other speakers have already finalized past them, would otherwise glue
  // a stale line to the bottom of the transcript forever.
  if (
    startMs <= 0 &&
    !!explicitSpeaker &&
    finalsAdvancedPastSpeaker(finalSentences, explicitSpeaker)
  ) {
    return activeTurnOnly(last);
  }

  // In-flight words join the turn already on screen; only an explicit,
  // *different* speaker opens a row. The commit path reaches the same answer for
  // the same words, by `resolveTurnIdentities` reading a hole with nothing named
  // after it as a continuation of the open turn, so nothing moves when the final
  // lands (LUM-0205). Asserted in
  // `transcriptTailView.liveCommittedAgreement.test.ts`.
  //
  // An *untimed* hypothesis keeps its older exemption: Speechmatics attaches a
  // throwaway provisional cluster to those and folds it back into the preceding
  // speaker on finalization, so honouring that label would open a row the
  // commit path never opens.
  const boundary = commitBoundary ?? last;
  const hasTiming = startMs > 0;
  const inheritsActiveTurn = !hasTiming && !boundary.isComplete;
  const laneSpeakerId = (inheritsActiveTurn ? null : explicitSpeaker) ?? boundary.speakerId;
  const laneStartMs = hasTiming ? startMs : boundary.endMs;

  if (opensNewTurn(boundary, laneSpeakerId, laneStartMs)) {
    return legacyAppendedTailRow(boundary, partial, laneSpeakerId, startMs, endMs);
  }

  // Final and partial events can cross in transit. Once the committed turn
  // covers the partial's entire time range, rendering that old hypothesis
  // again would briefly duplicate the final word. Judged against `boundary`
  // for the same reason the lane is: a merged row carries
  // `max(previous.endMs, next.endMs)`, so out-of-order finals could make it
  // claim audio the committed turn never covered and swallow live words.
  if (endMs > 0 && boundary.endMs > 0 && endMs <= boundary.endMs) {
    return activeTurnOnly(last);
  }

  return {
    kind: 'append',
    hideTrailingFinal: true,
    committedPrefixText: last.text,
    sentence: {
      ...last,
      id: last.id,
      endMs: Math.max(last.endMs, endMs),
      text: liveTurnDisplayText(last.text, partial.text),
      isComplete: false,
    },
  };
}

/**
 * The in-flight turn as its own row below the committed transcript.
 *
 * Current-format append path. Immutable membership has already established
 * that this is a distinct row, so punctuation, overlap, and neighbouring
 * speaker chrome are not allowed to suppress it.
 */
function appendedTailRow(
  partial: TranscriptSegment,
  speakerId: string | null,
  startMs: number,
  endMs: number,
  turnKey: string | null,
  displayKey?: string
): TailViewState {
  const text = partial.text.trim();
  if (!text) return { kind: 'none' };
  return {
    kind: 'append',
    sentence: {
      id: displayKey ?? turnKey ?? partial.id,
      ...(displayKey ? { displayKey } : {}),
      turnKey,
      speakerId,
      startMs,
      endMs,
      text,
      speakerUpdatedAt: partial.speaker_updated_at ?? null,
      speakerUpdateReason: partial.speaker_update_reason ?? null,
      isComplete: SENTENCE_END.test(text),
    },
  };
}

/** Keyless compatibility append with the historical stale-echo suppression. */
function legacyAppendedTailRow(
  last: TurnBoundaryRow,
  partial: TranscriptSegment,
  speakerId: string | null,
  startMs: number,
  endMs: number
): TailViewState {
  // A hypothesis that starts inside audio a *finished* row already committed is
  // a re-emission, not new speech. Speechmatics does this: after the next
  // speaker's final lands it repeats the previous speaker's finalized
  // hypothesis with its original timing, and rendering it puts a second copy of
  // those words at the bottom of the screen.
  //
  // The completeness test is what separates that from a real interruption. If
  // the last row is still mid-utterance, someone talking over it is exactly
  // what an overlapping partial means, and it belongs on its own row.
  const overlapsCommittedAudio = startMs > 0 && last.endMs > 0 && startMs < last.endMs;
  if (overlapsCommittedAudio && (last.isComplete || speakerId === last.speakerId)) {
    return { kind: 'none' };
  }
  return appendedTailRow(partial, speakerId, startMs, endMs, null);
}

/** Prefix row count for live-caption rendering (stable finals above the tail). */
export function tailPrefixCount(finalSentences: Sentence[], tail: TailViewState): number {
  if (tail.kind === 'append' && tail.hideTrailingFinal) {
    return Math.max(0, finalSentences.length - 1);
  }
  return finalSentences.length;
}

/**
 * Identity for the one action that may move the transcript viewport. Speaker
 * attribution is deliberately excluded: assigning a name to the same
 * in-flight utterance must update its chrome in place, never snap the user
 * back to the bottom or make the line appear to jump.
 */
export function tailScrollFollowKey(
  finalCount: number,
  prefixCount: number,
  tail: TailViewState
): string {
  const tailKey =
    tail.kind === 'append'
      ? `append:${tail.sentence.id}|${tail.hideTrailingFinal ? 'hide' : 'full'}`
      : 'none';
  return `${prefixCount}|${finalCount}|${tailKey}`;
}

/** Full merged list for scroll metrics / playback — cheap when partial is null. */
export function sentencesWithPartial(
  finalSentences: Sentence[],
  partial: TranscriptSegment | null
): Sentence[] {
  if (!partial) return finalSentences;
  const tail = resolveTailViewState(finalSentences, partial);
  if (tail.kind === 'none') return finalSentences;
  const prefix = finalSentences.slice(0, tailPrefixCount(finalSentences, tail));
  return [...prefix, tail.sentence];
}
