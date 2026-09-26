import type { CSSProperties } from 'react';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import {
  sourceAttributionBoundary,
  sourceAttributionKind,
  sourceFragmentKey,
} from './sourceAttribution.js';
import { projectPresentationSentences } from './transcriptPresentation.js';
import { resolveTailViewState, tailPrefixCount } from './transcriptTailView.js';
import {
  SENTENCE_END,
  backendTurnKey,
  opensNewTurn,
  resolveTurnIdentities,
} from './transcriptTurns.js';

export interface SentenceOwnershipSpan {
  id: string;
  segmentIds: string[];
  turnKey: string | null;
  speakerId: string | null;
  startMs: number;
  endMs: number;
  text: string;
}

export interface Sentence {
  /** Exact source slices inside a stable presentation container. */
  ownershipSpans?: SentenceOwnershipSpan[];
  /** Stable view identity: backend turn, source fragment, or legacy segment. */
  id: string;
  /** View identity when source evidence divides one backend membership. */
  displayKey?: string;
  /** Immutable row membership. `null` only for legacy/keyless data. */
  turnKey?: string | null;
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

function rawSpeakerId(segment: TranscriptSegment): string | null {
  return segment.speaker_id ?? segment.speakerId ?? null;
}

/**
 * Resolve speaker holes only inside the all-keyless compatibility lane.
 * Current-format membership never consults neighbours or word count.
 */
function legacyTurnIdentities(
  segments: TranscriptSegment[],
  speakerBefore: string | null
): (string | null)[] {
  if (segments.some((segment) => sourceAttributionKind(segment) !== null)) {
    const identities: (string | null)[] = [];
    let index = 0;
    while (index < segments.length) {
      const row = segments[index] as TranscriptSegment;
      if (sourceAttributionKind(row) !== null) {
        identities.push(rawSpeakerId(row));
        index++;
        continue;
      }
      let end = index + 1;
      while (end < segments.length && sourceAttributionKind(segments[end]) === null) end++;
      for (const owner of legacyTurnIdentities(
        segments.slice(index, end),
        index === 0 ? speakerBefore : null
      ))
        identities.push(owner);
      index = end;
    }
    return identities;
  }
  const result: (string | null)[] = new Array(segments.length).fill(null);
  const keys = segments.map(backendTurnKey);
  if (keys.every((key) => key === null)) {
    return resolveTurnIdentities(
      segments.map(rawSpeakerId),
      segments.map((segment) => segment.text ?? ''),
      speakerBefore
    );
  }

  // A mixed list is current-format data with an explicitly keyless island.
  // Keep that island neutral/legacy-local; a keyed neighbour is not authority
  // to absorb it.
  let index = 0;
  while (index < segments.length) {
    if (keys[index] !== null) {
      result[index] = rawSpeakerId(segments[index] as TranscriptSegment);
      index++;
      continue;
    }
    let end = index;
    while (end + 1 < segments.length && keys[end + 1] === null) end++;
    const run = segments.slice(index, end + 1);
    const resolved = resolveTurnIdentities(
      run.map(rawSpeakerId),
      run.map((segment) => segment.text ?? ''),
      null
    );
    for (let member = index; member <= end; member++) {
      result[member] = resolved[member - index] ?? null;
    }
    index = end + 1;
  }
  return result;
}

function opensMembershipRow(
  current: Sentence | null,
  turnKey: string | null,
  speakerId: string | null,
  startMs: number,
  segment: TranscriptSegment
): boolean {
  if (!current || sourceAttributionBoundary(current, segment)) return true;
  const currentTurnKey = backendTurnKey(current);
  if (turnKey !== null || currentTurnKey !== null) {
    return turnKey === null || currentTurnKey === null || turnKey !== currentTurnKey;
  }
  return opensNewTurn(current, speakerId, startMs);
}

/**
 * How many finals in each keyed row carry each speaker, so the row can be named
 * for the one most of them carry (LUM-0225).
 *
 * ## Why the name is a vote and not the newest final
 *
 * A rendered row is the Rust turn ledger's row. Measured on the three committed
 * captures, every final carries a valid `turn_key` (264 / 59 / 61 of
 * 264 / 59 / 61) and distinct keys equal rendered rows (15 / 39 / 19), so
 * nothing in `transcriptTurns.ts` decides a single boundary on current data —
 * see the note at the top of that file. What this layer still decides is the
 * name, and it used to hand that to whichever member final carried the newest
 * `speaker_updated_at`.
 *
 * One final then outvoted every other one in the row. Row 0.0-19.2 s of the
 * speechmatics capture holds 41 finals, 30 of them one cluster; the forty-first
 * is "don't" at 18.92-19.16 s and belongs to a second cluster — the next person
 * starting to talk — and because its timestamp was newest the whole nineteen
 * seconds printed that second person's name. Four speechmatics rows and one
 * elevenlabs row were named by a minority final that way, and over the
 * 501-frame replay a reader watched a row change whose name it printed 8 times.
 *
 * ## What it is not
 *
 * This decides who to name, never where a row starts or ends. It cannot absorb
 * one person's words into another's row (LUM-0205) and it cannot shatter one
 * person's turn (LUM-0207), because it moves no boundary — the captures confirm
 * it, with rendered rows 15 / 39 / 19 and rows-per-monologue-span 1.36 / 1.95 /
 * 2.71 unchanged either side of the change. It does not fix either defect
 * either: the row that swallows A's 96.27-98.96 s interjection is one turn key
 * by the ledger's own decision, and no name printed on it separates those words.
 *
 * ## The alternative the contract asks for, and why it lost
 *
 * "A row's name is fixed when the turn opens" would be the newest final's
 * opposite, and it is the right instinct: it is the only rule under which a
 * name a reader has read never changes. It loses on the captures because turns
 * routinely open on a stray final belonging to the *previous* speaker.
 * Speechmatics 74.8-83.6 s opens with a single final of the outgoing speaker
 * and then holds 17 of the incoming one; 83.6-86.0 s opens with two against
 * four. Both would print the wrong name for good. Scored end to end it also took
 * interjection row-recall from 2/2 to 1/2 on speechmatics, because a row whose
 * neighbour now shares its name stops reading as a separate turn at all.
 *
 * Plurality pays for that with the thing the fixed rule buys: a row's name can
 * still change as finals land. Measured, it changes twice in the speechmatics
 * meeting against the shipped rule's eight, and both times it is a row
 * correcting a stray opening final within a second or two.
 *
 * ## Why a WeakMap and not a field on {@link Sentence}
 *
 * The newest-timestamp rule needed no memory: `speakerUpdatedAt` already rides
 * on the row, which is exactly why it was reachable. A vote needs the counts,
 * and both grouping paths have to reach the same verdict or the live transcript
 * and the reloaded one disagree about who spoke (LUM-0191). Keeping the counts
 * beside the row rather than inside it means every existing caller, snapshot
 * and equality assertion still sees the same object shape.
 */
const keyedRowAttributions = new WeakMap<Sentence, Map<string, number>>();

/** The row's tally, created on first use. */
function attributionsOf(sentence: Sentence): Map<string, number> {
  let tally = keyedRowAttributions.get(sentence);
  if (!tally) {
    tally = new Map();
    keyedRowAttributions.set(sentence, tally);
  }
  return tally;
}

/**
 * Count one more final for `speakerId` and return who the row is now named for,
 * or `null` while no member has been attributed at all.
 *
 * Ties go to the speaker that reached the count first, which is the order the
 * finals arrived in. Both grouping paths walk a turn's finals in that same
 * order — a turn's members are contiguous, and the incremental path resumes at
 * a row boundary, which is a turn boundary — so both settle a tie the same way.
 */
function tallyAttribution(sentence: Sentence, speakerId: string | null): string | null {
  const tally = attributionsOf(sentence);
  if (speakerId !== null) tally.set(speakerId, (tally.get(speakerId) ?? 0) + 1);
  let leader: string | null = null;
  let leading = 0;
  for (const [id, count] of tally) {
    if (count > leading) {
      leading = count;
      leader = id;
    }
  }
  return leader;
}

/** Carry a row's tally onto the clone that replaces it, so the count survives. */
function inheritAttributions(clone: Sentence, original: Sentence): void {
  const tally = keyedRowAttributions.get(original);
  if (tally) keyedRowAttributions.set(clone, new Map(tally));
}

function applyKeyedSpeakerChrome(
  sentence: Sentence,
  segment: TranscriptSegment,
  segmentSpeakerId: string | null
): void {
  if (backendTurnKey(sentence) === null) return;
  const named = tallyAttribution(sentence, segmentSpeakerId);
  if (named !== null) sentence.speakerId = named;
  // The chrome still tracks the newest attribution event in the row, because
  // that is what it reports: when this row was last spoken about, and why. It
  // no longer decides *who*. A row whose name did not move can still carry the
  // reason a member final was re-attributed, which is what the auto-heal marker
  // reads (`isAutoHealedSentence`).
  const updatedAt = segment.speaker_updated_at ?? segment.speakerUpdatedAt ?? null;
  if (
    updatedAt != null &&
    (sentence.speakerUpdatedAt == null || updatedAt >= sentence.speakerUpdatedAt)
  ) {
    sentence.speakerUpdatedAt = updatedAt;
    sentence.speakerUpdateReason =
      segment.speaker_update_reason ?? segment.speakerUpdateReason ?? sentence.speakerUpdateReason;
  }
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
  'acoustic_source_corrected',
  // The live row attributor's correction of a speaker it had already shown
  // (`LOCAL_ROW_RELABEL` in live_transcript_buffer/row_attribution.rs); its
  // first answer on a row (`local_row_attribution`) is not a correction.
  'local_row_relabel',
  // The same attributor finding two of its speakers were one person and moving
  // one's rows onto the other (`LOCAL_ROW_MERGE`).
  'local_row_merge',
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
 * Current-format segments concatenate only when their immutable turn keys
 * match. Keyless legacy segments retain the historical speaker fallback.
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

  // Identities resolve over the batch, seeded with the speaker the open row
  // already carries so a hole arriving first in the batch can still be read as a
  // continuation of it.
  //
  // Append-only, so the seed is the best "who spoke before this" available: a
  // hole that continued the open row in one call cannot be taken back out of it
  // in the next, however the following batch turns out. That is the difference
  // between this helper and {@link groupIntoSentencesWithSpans}, which is handed
  // the whole array and re-judges. Nothing in the app calls this function today
  // — the live path is `regroupIncrementally` — and the difference is why it
  // must not become the live path without re-reading this.
  const seeded = legacyTurnIdentities(
    newSegments,
    backendTurnKey(current) === null && sourceAttributionKind(current) === null
      ? (current?.speakerId ?? null)
      : null
  );

  for (const [batchIndex, seg] of newSegments.entries()) {
    const text = seg.text.trim();
    if (!text) continue;
    const turnKey = backendTurnKey(seg);
    const turnSpeakerId = turnKey === null ? (seeded[batchIndex] ?? null) : rawSpeakerId(seg);
    const startMs = Number(seg.start_ms ?? seg.startMs ?? 0);
    const endMs = Number(seg.end_ms ?? seg.endMs ?? startMs);
    const startMsSafe = Number.isFinite(startMs) ? startMs : 0;
    const endMsSafe = Number.isFinite(endMs) ? endMs : startMsSafe;

    const shouldStartNew = opensMembershipRow(current, turnKey, turnSpeakerId, startMsSafe, seg);

    if (shouldStartNew) {
      const displayKey: string | undefined =
        turnKey !== null && backendTurnKey(current) === turnKey
          ? sourceFragmentKey(turnKey, seg.id)
          : undefined;
      current = {
        id: displayKey ?? turnKey ?? seg.id,
        ...(displayKey ? { displayKey } : {}),
        turnKey,
        // The resolved identity, matching `groupIntoSentencesWithSpans`. This read
        // the raw `speaker_id` field, which was invisible while a seam hole
        // resolved to `null` — raw and resolved were the same value there — and
        // became visible the moment the seam arm started naming one: a batch
        // containing `[spk-d, null, null, spk-b]` opened a row per unattributed
        // final, each carrying no name, where the one-pass grouper opens one row
        // carrying `spk-b`. Two implementations of the committed path answering
        // the boundary question differently is LUM-0191, and it is asserted in
        // `transcript.test.ts` ("re-judges the hole once the whole batch is in
        // hand").
        speakerId: turnSpeakerId,
        startMs: startMsSafe,
        endMs: endMsSafe,
        text,
        speakerUpdatedAt: seg.speaker_updated_at ?? seg.speakerUpdatedAt ?? null,
        speakerUpdateReason: seg.speaker_update_reason ?? seg.speakerUpdateReason ?? null,
        isComplete: SENTENCE_END.test(text),
      };
      if (turnKey !== null) tallyAttribution(current, turnSpeakerId);
      out.push(current);
    } else {
      // current is non-null when shouldStartNew is false. The tail object is
      // referentially shared with `prevSentences`; clone before mutating so we
      // do not retroactively edit the caller's previous-render snapshot.
      const tailIdx = out.length - 1;
      const c = { ...(current as Sentence) };
      inheritAttributions(c, current as Sentence);
      // One space, unconditionally — the same rule as
      // `groupIntoSentencesWithSpans` and as `export.rs`'s `joined_text`.
      //
      // This used to read `const sep = /[.,!?:;]$/.test(c.text) ? ' ' : ' ';`,
      // which returns a space in both branches. It looked like it decided
      // something and decided nothing, and the question it looked like it was
      // asking was a real one: whether the next fragment starts a new word or
      // resumes the previous one. A space is wrong for a fragment that resumes:
      // where one row ends on the first syllables of a word and the next begins
      // with the rest, a space between them splits that word on screen.
      //
      // It used to be hardcoded rather than answered, because the answer was
      // not available here. Soniox streams sub-word tokens where the space
      // belongs to the first token of a new word (measured on a live session:
      // 78 leading, 0 trailing, 61 neither of 139 final tokens), and that
      // leading space is the only signal that distinguishes the two cases —
      // it was trimmed off before the row was persisted, so every stored row
      // was byte-identical in shape whichever it was, and no display rule
      // could invent the bit back without gluing legitimate words together.
      //
      // LUM-0244 repaired this at ingest instead, which is where the comment
      // above said it belonged. The Soniox adapter (`flush_segment` in
      // `soniox.rs`) knows *why* each segment boundary closed —
      // `SonioxFlushReason` — and only one reason, the duration-cap flush this
      // file invents rather than the vendor or the stream declaring a word
      // over, is ever eligible to have landed mid-word. That boundary is now
      // cut at the last provable word boundary inside the accumulation
      // (`SegmentAccum::last_word_boundary_index`): the complete-words prefix
      // is committed and the word still in flight stays in the accumulator,
      // so a genuine mid-word split never reaches this file as two segments
      // to join in the first place. Two segments arriving here are always two
      // distinct words, so the unconditional space stays correct and no
      // per-row flag is needed on this side.
      c.text = `${c.text} ${text}`;
      c.endMs = endMsSafe;
      applyKeyedSpeakerChrome(c, seg, turnSpeakerId);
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
 *
 * @param establishedMembership segment index → id of the row that segment is
 * already rendered inside.
 *
 * The other half of stickiness, and the half `establishedBreaks` cannot do.
 * A set of break indices makes an *existing* break survive; it cannot stop a
 * *new* one from opening in the middle of a row a reader is already reading,
 * which is the measured D1-A defect: on the committed captures a late
 * `null → id` transition opened a break inside a rendered row 9 times on
 * speechmatics (441 characters taken off rows already on screen) and once on
 * elevenlabs (50 characters). Passing membership lets a caller say "this
 * segment is already in that row", and the row keeps it.
 *
 * Honoured narrowly, because the wide version is a different defect. A segment
 * that now carries a *different named* speaker always breaks, however long it
 * has been rendered where it is. Keeping it would print one person's words
 * under another person's name, which is what the break rule in
 * `transcriptTurns.ts` was just changed to stop; row stability is worth a lot
 * and it is not worth that. So membership can suppress exactly one break: the
 * one an *unattributed* segment opens against a named row.
 *
 * Which is a real trade and not a free win, so say it plainly. Suppressing that
 * break re-admits LUM-0205's absorption for that one segment: the row keeps the
 * name it already had and the unattributed words sit under it. The argument for
 * allowing it is that the reader is already looking at those words in that row,
 * so no name is newly asserted and nothing moves. The argument against is the
 * measurement that motivated this whole change — unattributed finals are
 * routinely somebody else's words. Whoever passes this map is making that trade
 * and owes the run a number for it; the row-truth gate's label assertion is
 * what prices it.
 *
 * An `establishedBreaks` entry wins over membership at the same index. A break
 * already drawn there means the row *starts* at that segment, so the two never
 * genuinely disagree; the precedence is written down so a future reader does
 * not have to work out which way the `||` falls.
 *
 * No caller passes this yet, so it changes nothing today — every number
 * measured for this change is attributable to the break and the identity rules
 * alone.
 *
 * And it now cannot change anything even if a caller does. The suppression needs
 * a segment whose resolved identity is `null` at a point where a break would
 * otherwise fire, and the seam rule left no such input: a hole resolves to the
 * open row's own speaker (no break to suppress), or to the speaker named after it
 * (a contradiction this guard must refuse), or to `null` only when nothing at all
 * was named before it — and then no named row is open, so `opensNewTurn` does not
 * break either. Asserted as inertness rather than deleted in
 * `transcript.test.ts` ("can no longer hold an unattributed segment in the row it
 * is rendered inside"), because this is the shape a future unit reaches for and
 * the note it needs is that the guards are still right and the resolution rule is
 * what closed the door.
 *
 * @param speakerBefore the last speaker the engine named before `segments[0]`,
 * for a caller regrouping a window of a longer transcript.
 *
 * Required, not optional, for a windowed caller: the pre-pass below asks what the
 * engine said on *both* sides of a hole, and a window starting at a hole has
 * thrown the left-hand side away. `regroupIncrementally` is that caller, and
 * without the seed it resolved a hole at its resume point to "nobody" where the
 * same meeting regrouped whole resolves it to the speaker around it — one
 * transcript live, a different one after a reload, which is the defect
 * `incrementalGrouping.ts` exists to prevent.
 */
export function groupIntoSentencesWithSpans(
  segments: TranscriptSegment[],
  establishedBreaks?: ReadonlySet<number>,
  establishedMembership?: ReadonlyMap<number, string>,
  speakerBefore?: string | null
): GroupedSentences {
  if (segments.some((segment) => segment.presentation != null)) {
    return projectPresentationSentences(segments, (legacy) =>
      groupIntoSentencesWithSpans(legacy, undefined, undefined, speakerBefore)
    );
  }
  const sentences: Sentence[] = [];
  const firstSegmentIndex: number[] = [];
  let current: Sentence | null = null;

  // One pass over the whole array first, because the boundary question cannot be
  // answered from the left alone: whether a hole in attribution is one person's
  // own speech or the seam between two people is decided by what the engine said
  // on *both* sides of it. See `resolveTurnIdentities`.
  //
  // "The whole array" is the whole array the caller is grouping, which for a
  // windowed caller is not the whole meeting — hence `speakerBefore`, which
  // carries the left-hand side across the window's edge.
  const turnIdentities = legacyTurnIdentities(segments, speakerBefore ?? null);

  for (let index = 0; index < segments.length; index++) {
    const seg = segments[index];
    if (!seg) continue;
    const text = seg.text.trim();
    if (!text) continue;
    const turnKey = backendTurnKey(seg);
    const turnSpeakerId = turnKey === null ? (turnIdentities[index] ?? null) : rawSpeakerId(seg);
    const startMs = Number(seg.start_ms ?? seg.startMs ?? 0);
    const endMs = Number(seg.end_ms ?? seg.endMs ?? startMs);
    const startMsSafe = Number.isFinite(startMs) ? startMs : 0;
    const endMsSafe = Number.isFinite(endMs) ? endMs : startMsSafe;

    // Read from the pushed list rather than `current`: the branch below narrows
    // `current`, and the last pushed sentence is the same row.
    const openRow = sentences.length > 0 ? sentences[sentences.length - 1] : undefined;
    const openSpeakerId: string | null = openRow?.speakerId ?? null;
    // Membership can only ever suppress a break, never open one, and only when
    // the segment's resolved identity does not contradict the row it would join.
    //
    // `turnSpeakerId`, not the raw `speakerId`, and that is the whole point of
    // the clause. The break this test suppresses is judged on the resolved
    // identity a few lines down, so testing the raw field asked a different
    // question than the one being answered: if the pre-pass resolves a hole to X
    // while the open row is Y, `speakerId === null` was still true, membership
    // still suppressed the break, and the segment joined Y's row and was read
    // under Y's name — the absorption this whole change exists to stop, arriving
    // through the one parameter that was supposed to be the conservative half.
    // Nothing could reach it while no caller passed the map; the map now has a
    // caller in sight, so it is closed before it acquires one.
    const heldByOpenRow =
      !sourceAttributionBoundary(openRow, seg) &&
      turnKey === null &&
      backendTurnKey(openRow) === null &&
      openRow !== undefined &&
      establishedMembership?.get(index) === openRow.id &&
      (turnSpeakerId === null || openSpeakerId === turnSpeakerId);
    if (
      (turnKey === null && establishedBreaks?.has(index)) ||
      (!heldByOpenRow && opensMembershipRow(current, turnKey, turnSpeakerId, startMsSafe, seg))
    ) {
      // A row asserts the identity of the speech in it, and nothing else.
      //
      // This line used to read
      // `continuesTurn = hadOpenRow && (speakerId === null || openSpeakerId === speakerId)`
      // with `rowSpeakerId = continuesTurn ? openSpeakerId : speakerId`, so a
      // forced break at an *unattributed* segment still stamped the previous
      // row's speaker onto the new row. The reason it was chosen: back when row
      // length could end a turn, a length split landing on an unattributed
      // segment produced an "Unknown speaker" row in the middle of somebody's
      // sentence — measured on the AMI meeting slice, the one such row left
      // after LUM-0205 folded the other 27 away (LUM-0206).
      //
      // Why it is now wrong. Length stopped ending a turn (LUM-0207), so the
      // producer that clause was written for no longer exists; what reaches it
      // instead is a genuine "the engine has no opinion here" break. Measured
      // in this tree, forcing the break while keeping the inheritance produces
      // a *pure* row wearing somebody else's name:
      //
      //   shipped, no forced break:    [["D","Long stretch by D. Yeah. The main"]]
      //   break forced, id inherited:  [["D","Long stretch by D."],["D","Yeah. The main"]]
      //
      // The second line is B's words under D's name, and a gate that measures
      // only row purity reports it as fixed. That is the fake green this
      // repository published four times, and it is why the break and the
      // inheritance had to change together rather than in two units.
      //
      // The `openSpeakerId === speakerId` arm was never load-bearing: it
      // returned `speakerId` by another route. So the honest rule is the
      // identity of the speech, and `openSpeakerId` survives only for the
      // membership test above.
      //
      // `turnSpeakerId`, and the difference from the reverted clause is the
      // whole of it: `openSpeakerId` is *the row above's name*, asserted
      // whatever the evidence; `turnSpeakerId` is what the engine's own finals
      // say about this speech, read on both sides (`resolveTurnIdentities`). For
      // a named segment they are the same value. They differ only where a row
      // *starts* at a hole the two-sided evidence has already claimed, and that
      // needs a break the identity rule did not ask for — which is exactly what
      // `establishedBreaks` is: a row that is on screen stays on screen
      // (LUM-0202).
      //
      // Measured in this tree, that combination is reachable and a reader sees
      // it. Frames `sp1 "One." / null "two and" / null "three." / sp2 "four."`
      // then the ordinary late attribution `three. -> sp1`: the hole is a
      // three-word seam in the first frame, so a row opens at it under sp2's
      // name, and in the second frame the remaining hole is bracketed by sp1 on
      // both sides. Regrouped whole the second frame is one row,
      // `sp1 "One. two and three."`. On the live path the drawn break survives, so
      // the row stays — correctly, moving it is LUM-0202 — but with the raw field
      // as its name the reader got `Speaker 1 / Unknown speaker / Speaker 1`
      // across three rows of one person's sentence, and a reload of the same
      // meeting named all of it. That is a live-versus-saved disagreement about
      // *who spoke*, which is worse than the row-count disagreement LUM-0202
      // deliberately accepts. The exact frames are in
      // `incrementalGrouping.test.ts` ("names a hole the same way live and after
      // a reload"); the hole is three words there rather than two because a
      // shorter one is read as sp1's own tail and never opens a row at all.
      //
      // Two alternatives were measured and rejected. Dropping the drawn break so
      // the row merges away is LUM-0202 itself — words move up a line while
      // somebody is reading them, and `captionRowStability.test.ts` is the gate
      // that prices it. Leaving the name off is what the reviews blocked.
      //
      // The Rust export's txt and md formatters already read the resolved
      // identity, not the raw field: `export.rs:106-112` and `:163-174` call
      // `resolve_turn_identities(segments)` and hand the *resolved* value to
      // `turn_heading`. The raw field survives only at `:138` (srt) and `:234`
      // (json), two paths that never run the pre-pass at all. The claim that
      // stood here — that the export "mirrors the same rule with the raw field"
      // — was wrong about another file, and it was still wrong after this
      // rule changed; a reviewer measured it and it is corrected rather than
      // deleted so the next reader does not go looking for a difference at a
      // line that already matches.
      //
      // What does differ, and belongs to whoever owns `export.rs`: this rule
      // gives a seam hole a name, so on the three captures the screen now has
      // zero rows with no speaker where it had 4 / 1 / 2. `turn_heading`'s
      // `None` arm writes `Speaker:`, so any hole the Rust side still resolves
      // to `None` is exported under a name the screen never shows. Mirroring
      // needs the word count that this file now passes into
      // `resolveTurnIdentities`, which `export.rs` has and does not use.
      const displayKey: string | undefined =
        turnKey !== null && backendTurnKey(current) === turnKey
          ? sourceFragmentKey(turnKey, seg.id)
          : undefined;
      current = {
        id: displayKey ?? turnKey ?? seg.id,
        ...(displayKey ? { displayKey } : {}),
        turnKey,
        speakerId: turnSpeakerId,
        startMs: startMsSafe,
        endMs: endMsSafe,
        text,
        speakerUpdatedAt: seg.speaker_updated_at ?? seg.speakerUpdatedAt ?? null,
        speakerUpdateReason: seg.speaker_update_reason ?? seg.speakerUpdateReason ?? null,
        isComplete: SENTENCE_END.test(text),
      };
      if (turnKey !== null) tallyAttribution(current, turnSpeakerId);
      sentences.push(current);
      firstSegmentIndex.push(index);
    } else {
      const c = current as Sentence;
      // One space, unconditionally — the identical join in
      // `appendSegmentsToSentences` above carries the full explanation,
      // including why a vendor sub-word split (LUM-0244) can no longer land
      // here as two segments to join: the duration-cap boundary is cut at the
      // last provable word boundary inside the accumulation, at ingest, in
      // the Soniox adapter.
      c.text = `${c.text} ${text}`;
      c.endMs = endMsSafe;
      applyKeyedSpeakerChrome(c, seg, turnSpeakerId);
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
 * Group current vendor finals by immutable backend membership. Old documents
 * without membership retain the legacy speaker resolver.
 *
 * The function preserves the order and timestamps of the input segments;
 * each current-format sentence's id is its turn key so partial, final, and
 * owner-heal renders keep one React identity.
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
 * Stable presentation owner for a diarized speaker id.
 *
 * Saved-profile links take precedence over the vendor/engine cluster id. An
 * unattributed line deliberately has no owner and therefore cannot be folded
 * into either neighbour.
 */
export function canonicalSpeakerOwnerKey(
  speakerId: string | null,
  identities?: ReadonlyMap<string, string>
): string | null {
  if (!speakerId) return null;
  return identities?.get(speakerId) ?? `speaker:${speakerId}`;
}

/**
 * True only when two adjacent rows have the same established display owner.
 *
 * An unattributed row never continues anybody: saying it does would assert an
 * identity nothing established.
 */
export function continuesCanonicalSpeaker(
  previous: Pick<Sentence, 'speakerId'> | null,
  current: Pick<Sentence, 'speakerId'>,
  identities?: ReadonlyMap<string, string>
): boolean {
  if (!previous) return false;
  const previousKey = canonicalSpeakerOwnerKey(previous.speakerId, identities);
  const currentKey = canonicalSpeakerOwnerKey(current.speakerId, identities);
  return previousKey !== null && currentKey !== null && previousKey === currentKey;
}

/**
 * Mirrors `live_transcript_buffer.rs`'s `FINALIZE_ADJACENCY_GAP_MS` (750) and
 * `FINALIZE_MAX_UNATTRIBUTED_RUN_MS` (1_200) — the backend's own bounds on this
 * identical inference. A null run outside this envelope is one the backend
 * already looked at and declined to heal (too long, too far from a named
 * neighbour, or `acoustically_contradicted`), and the display layer must not
 * be more permissive than the evidence-holding side.
 */
const BRIDGE_ADJACENCY_GAP_MS = 750;
const BRIDGE_MAX_UNATTRIBUTED_RUN_MS = 1_200;

/**
 * How long a real silence between two rows of the identical raw cluster may
 * run before the display starts a fresh turn and reprints the name, even with
 * no unattributed row in between.
 *
 * `continuesCanonicalSpeaker`'s direct-adjacency path carried no time bound at
 * all until this constant: two rows sharing the same raw id bridged
 * regardless of the silence between them. Independent review found this lets
 * a genuinely long pause disappear — a whole stretch of continuous speech can
 * read with nobody's name printed anywhere in it (LUM-0192, "the zero-headers
 * blind spot"; `reviewer-display-grouping.md` finding 6).
 *
 * Not `FINALIZE_ADJACENCY_GAP_MS` (750 ms): that bound's own doc comment in
 * `live_transcript_buffer.rs` says it is "deliberately narrower than a normal
 * conversational pause" — it heals a vendor tail-token drain lag, not a real
 * silence, and would re-head after an ordinary breath. This repository's own
 * speaker-timing constants treat **eight seconds** as the significant scale
 * for a real turn instead: `DEFAULT_LOCAL_CONTEXT_ADVANCE_MS`'s own comment
 * sizes its 4 s cadence against "an 8 s speaker handoff", and
 * `MIN_SUSTAINED_LOCAL_SPEECH_MS` (also `live_transcript_buffer.rs`, 8_000) is
 * that same file's own floor for "a clean sustained turn" significant enough
 * to stand on its own. 8 s, not the 4 s cadence itself, because the cadence is
 * a sampling rate — a claim about how often the engine re-samples context —
 * not a claim about how long a pause reads as "clearly perceptible" to a
 * transcript reader; reusing it here would re-head mid-sentence on an
 * ordinary filled pause.
 */
const MAX_DIRECT_CONTINUATION_GAP_MS = 8_000;

/** What `stepSpeakerContinuation` carries from one row to the next. */
export interface SpeakerContinuationState {
  lastNamedSpeakerId: string | null;
  lastNamedEndMs: number | null;
  /** Start of the in-progress run of unattributed rows, or `null` if none. */
  unattributedRunStartMs: number | null;
}

export const INITIAL_SPEAKER_CONTINUATION_STATE: SpeakerContinuationState = {
  lastNamedSpeakerId: null,
  lastNamedEndMs: null,
  unattributedRunStartMs: null,
};

type TimedSentence = Pick<Sentence, 'speakerId' | 'startMs' | 'endMs'>;

/**
 * One row of `markSpeakerContinuations`'s walk, factored out so a caller that
 * is not walking a full array — the live tail, which judges one in-progress
 * row against the committed sentences behind it
 * (`LiveTranscriptPartialLayer.tsx`) — computes the identical rule rather than
 * a narrower approximation of it (LUM-0191's lesson: two implementations of
 * one boundary question drift).
 *
 * `sentence` also continues the last **named** row across a short run of
 * honestly unattributed rows in between (LUM-0230 finding 1, LUM-0192),
 * bounded by `BRIDGE_ADJACENCY_GAP_MS` and `BRIDGE_MAX_UNATTRIBUTED_RUN_MS`:
 * the raw cluster id on both sides is not proof of continuity by itself, only
 * inside the same envelope the backend already sanctioned for the identical
 * inference. Deliberately the raw cluster id, not the saved-profile-aware
 * canonical key `continuesCanonicalSpeaker` otherwise uses; see LUM-0192.
 *
 * The direct-adjacency path (no unattributed row at all — `previous` is
 * already named) is bounded too, by `MAX_DIRECT_CONTINUATION_GAP_MS`: the
 * identical raw cluster on both sides is not proof of continuity across an
 * arbitrarily long real silence, only across one short enough that a reader
 * would not perceive a new turn starting.
 */
export function stepSpeakerContinuation(
  state: SpeakerContinuationState,
  previous: TimedSentence | null,
  sentence: TimedSentence,
  identities?: ReadonlyMap<string, string>
): { continues: boolean; next: SpeakerContinuationState } {
  const previousIsUnattributed = previous !== null && previous.speakerId === null;

  const bridgesUnattributedGap =
    previousIsUnattributed &&
    previous !== null &&
    sentence.speakerId !== null &&
    sentence.speakerId === state.lastNamedSpeakerId &&
    state.lastNamedEndMs !== null &&
    state.unattributedRunStartMs !== null &&
    state.unattributedRunStartMs - state.lastNamedEndMs <= BRIDGE_ADJACENCY_GAP_MS &&
    previous.endMs - state.unattributedRunStartMs <= BRIDGE_MAX_UNATTRIBUTED_RUN_MS &&
    sentence.startMs - previous.endMs <= BRIDGE_ADJACENCY_GAP_MS;

  const withinDirectContinuationGap =
    previous !== null && sentence.startMs - previous.endMs <= MAX_DIRECT_CONTINUATION_GAP_MS;

  const continues =
    bridgesUnattributedGap ||
    (withinDirectContinuationGap && continuesCanonicalSpeaker(previous, sentence, identities));

  let next: SpeakerContinuationState;
  if (sentence.speakerId === null) {
    const extendsRun =
      previousIsUnattributed &&
      previous !== null &&
      state.unattributedRunStartMs !== null &&
      sentence.startMs - previous.endMs <= BRIDGE_ADJACENCY_GAP_MS;
    next = {
      ...state,
      unattributedRunStartMs: extendsRun ? state.unattributedRunStartMs : sentence.startMs,
    };
  } else {
    next = {
      lastNamedSpeakerId: sentence.speakerId,
      lastNamedEndMs: sentence.endMs,
      unattributedRunStartMs: null,
    };
  }
  return { continues, next };
}

/**
 * The continuation state as of the end of `sentences`, for a caller that
 * needs to judge one more row — not in `sentences` itself — against it (the
 * live tail; see `stepSpeakerContinuation`).
 */
export function speakerContinuationStateAfter(
  sentences: readonly TimedSentence[],
  identities?: ReadonlyMap<string, string>
): SpeakerContinuationState {
  let state = INITIAL_SPEAKER_CONTINUATION_STATE;
  let previous: TimedSentence | null = null;
  for (const sentence of sentences) {
    state = stepSpeakerContinuation(state, previous, sentence, identities).next;
    previous = sentence;
  }
  return state;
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
export function markSpeakerContinuations(
  sentences: Sentence[],
  identities?: ReadonlyMap<string, string>
): Sentence[] {
  let changed = false;
  let state = INITIAL_SPEAKER_CONTINUATION_STATE;
  const marked = sentences.map((sentence, index) => {
    const previous = index > 0 ? (sentences[index - 1] ?? null) : null;
    const step = stepSpeakerContinuation(state, previous, sentence, identities);
    state = step.next;
    const continues = step.continues;
    if (continues === !!sentence.continuesSpeaker) return sentence;
    changed = true;
    return continues
      ? { ...sentence, continuesSpeaker: true }
      : { ...sentence, continuesSpeaker: false };
  });
  return changed ? marked : sentences;
}
