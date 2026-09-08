/**
 * Legacy/keyless turn-boundary compatibility (LUM-0191).
 *
 * Two places have to answer the same question — "does this speech open a new
 * transcript row?" — the live caption tail while words are still in flight, and
 * the final grouping once the provider commits them. They used to answer it with
 * two different rules. Whenever the answers differed, a phrase appeared at the
 * end of one line and then moved onto a line of its own (or back again) the
 * moment its final landed. That is the reflow that makes a live transcript hard
 * to read.
 *
 * Current rows carry an acoustic `turn_key`, which late speaker evidence may
 * revise. New recordings also carry presentation lineage: it preserves caption
 * text and position while exposing corrected ownership slices. Rows without
 * lineage use the acoustic key as their boundary. The speaker/neighbour rules
 * below remain only for old documents and explicitly keyless hypotheses.
 *
 * ---
 *
 * # READ THIS BEFORE CHANGING ANYTHING IN THIS FILE (LUM-0225)
 *
 * ## Nothing here runs on current data
 *
 * `resolveTurnIdentities`, `opensNewTurn`, the seam arm and
 * {@link SEAM_FRAGMENT_MAX_WORDS} are reached only when *every* segment in the
 * batch is keyless (`transcript.ts`, `legacyTurnIdentities`). Measured on the
 * three committed captures, every final carries a valid key — 264 / 59 / 61 of
 * 264 / 59 / 61 — and distinct keys equal rendered rows, 15 / 39 / 19. So this
 * file decides no boundary a reader has ever seen on current data, and a change
 * here cannot move the row-truth gate. If you are about to move
 * `SEAM_FRAGMENT_MAX_WORDS` to make a number move, that number moved for some
 * other reason. Reproduce the keylessness first:
 *
 * ```
 * node -e "const fs=require('fs');const fr=JSON.parse(fs.readFileSync(
 *   '.qa-fixtures/live-sequence/<capture>-rows.json','utf8'));const last=fr.at(-1);
 *   console.log(last.length, last.filter(r=>/^turn-[0-9a-f]{32}$/.test(r.turn_key??'')).length)"
 * ```
 *
 * A run reporting zero valid keys means the rules below really are under test.
 * Anything else means they are not.
 *
 * ## The contract the rows are actually judged against
 *
 * A rendered row is a claim that one named participant spoke every word in it,
 * and only evidence about who spoke may create, keep, or change that claim.
 * Four things follow, and they are what nobody had written down:
 *
 * 1. A final the engine did not attribute is not evidence about anybody. It may
 *    never rename a row and may never be claimed by a name that positive
 *    evidence contradicts.
 * 2. The default for an unattributed stretch is therefore to stay inside the row
 *    already open — not because it is known to be that speaker's, but because
 *    the reader is already reading that claim, nothing new is asserted and
 *    nothing moves on screen.
 * 3. That default is overridden, and the stretch gets a row of its own, exactly
 *    when there is positive evidence it is *not* the open speaker's speech —
 *    and "positive evidence" means the acoustic timeline, not the identity of
 *    the neighbours and not how many words the hole holds. Neighbour identity is
 *    provably blind to the case that matters: the engine labels the
 *    *interrupted* speaker on both sides of an interruption (A's 96.27-98.96 s
 *    turn is bracketed by B on all three vendors). Word count is fitted to four
 *    measured moments and says so below.
 * 4. Such a row says who spoke, from that same evidence. If the evidence
 *    separates but cannot name, the row may show a transient "still identifying"
 *    state — and that state is a deadline, not an answer. It resolves into a
 *    name or folds back into its neighbour within `MIN_CONFIRMED_LOCAL_SPEECH_MS`
 *    (5 000 ms), and it is never what a reader is left with when the meeting ends.
 *
 * Corollary, and it is the half this repository had never stated: a row's name
 * is a property of the turn, not of its newest member. A single late-attributed
 * final may never rename the row it sits in, and if a final's own identity
 * contradicts the row's, the answer is a new row, never a new name on the old
 * one. That half is now enforced where the keyed rows are actually named —
 * `applyKeyedSpeakerChrome` in `transcript.ts`.
 *
 * ## Why the lever below has not been pulled a third time
 *
 * Both shipped rules violate the contract in the same place: they decide from a
 * layer holding no evidence about who spoke. Continuing the open row claims the
 * hole for the open speaker with nothing supporting it (LUM-0205). Giving the
 * hole its own identity denies it to the open speaker with nothing supporting it
 * (LUM-0207). Each shipped, each drew an owner complaint, and each was measured
 * only at the end it was fixing.
 *
 * The two candidates that could satisfy clause 3 both need evidence that stops
 * inside `live_transcript_buffer.rs` and never reaches this process:
 * `LocalRangeEvidence` / `candidate_result()`, `local_speaker_at`, and
 * `unresolved_local_speech_at` (explicitly `#[allow(dead_code)]`, "the
 * display-layer consumer is a separate, owner-gated unit"). Neither can be
 * scored here, because the committed captures carry no acoustic field at all —
 * so implementing either means shipping a rule this tree cannot measure.
 *
 * And moving the split decision into the ledger is not a free win either: it is
 * the same lever one layer down, and the captures show both ends of it live at
 * once. Speechmatics is under-split — 15 rows over 264 finals, 7 of them holding
 * two named clusters, the longest 25.4 s. Soniox is over-split — 39 rows over 59
 * finals, and its rows-per-monologue-span gate is *already red*
 * ("86.0-92.2 s A talking without stopping, 5 rows, 3 headers"). Any single
 * threshold that helps one vendor there hurts the other, measured, today. So
 * whoever opens that lane owes the run both M1 (interjection recall) and M4
 * (rows per monologue span) from the same command, and a fresh capture that can
 * express the acoustic fields — not one of the two numbers again.
 */

/**
 * Retained for callers that still reason about turn gaps; no longer ends a row.
 *
 * It used to: the same speaker resuming after 1.5 s started a new row. Real
 * speech crosses that constantly mid-thought, so a single monologue shattered
 * into rows that each repeated the speaker's name (LUM-0207).
 */
export const LIVE_TURN_PAUSE_MS = 1_500;

/**
 * Retained for callers that reason about row length; no longer ends a turn.
 *
 * A long turn splits here so live rows stay readable.
 *
 * 200 characters is roughly one to two sentences, or about seven seconds of
 * speech. The previous 360 was introduced as a round number alongside
 * {@link LIVE_TURN_PAUSE_MS} and never tuned; measured against 20 s of real
 * vendor output — 345 characters, three sentences — it produced a single row,
 * which is the "appears as bulk, hard to follow" the owner reported. At 200 the
 * same passage is three rows, one per sentence.
 *
 * Shorter rows do not mean more movement: a break is sticky once drawn
 * (LUM-0202) and rows only ever end on sentence boundaries, so this chunks the
 * paragraph without adding churn.
 */
export const LIVE_TURN_MAX_CHARS = 200;

/**
 * Trailing sentence punctuation — a row is "complete" once it ends on one.
 *
 * This used to be `[.!?]`, which is only true of scripts that end a sentence
 * with an ASCII full stop. Bengali ends on the danda `।` (U+0964), Chinese and
 * Japanese on `。`, Urdu on `۔`, and none of them matched — so `isComplete` was
 * permanently false for those languages, every row rendered as still being
 * spoken, the paragraph never closed, and LUM-0202's row chunking had no
 * boundary to break on, collapsing a whole meeting toward one unbroken row
 * (LUM-0252).
 *
 * Deliberately excluded: `…` (U+2026). An ellipsis ends a sentence sometimes
 * and trails off mid-thought at least as often, and calling a trailing-off row
 * complete is the same defect pointed the other way.
 */
export const SENTENCE_TERMINATORS = [
  '.', // ASCII, and most Latin-script languages
  '!',
  '?',
  '\u0964', // । Devanagari danda — Bengali, Hindi, Nepali, Marathi, Sanskrit
  '\u0965', // ॥ double danda
  '\u3002', // 。 ideographic full stop — Chinese, Japanese
  '\uFF01', // ！ fullwidth exclamation
  '\uFF1F', // ？ fullwidth question
  '\uFF0E', // ． fullwidth full stop
  '\u061F', // ؟ Arabic question mark
  '\u06D4', // ۔ Arabic full stop — Urdu
  '\u0589', // ։ Armenian full stop
  '\u1362', // ። Ethiopic full stop
] as const;

/**
 * Closing punctuation allowed to trail a terminator — a quoted sentence still
 * ends. Includes the CJK brackets, since a `。` is routinely followed by 」or）.
 *
 * Whitespace is allowed *before* it, because French puts a space inside the
 * closing guillemet: `nous l'avons envoyé. »`.
 */
const SENTENCE_TRAILERS = '["\'\u201D\u2019\u300D\u300F\uFF09\u00BB]';

export const SENTENCE_END = new RegExp(
  // charCodeAt rather than codePointAt: every terminator above is a single BMP
  // code point, and charCodeAt is typed as a plain number, so the class is built
  // without a non-null assertion that could silently emit "undefined".
  `[${SENTENCE_TERMINATORS.map((c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, '0')}`).join('')}](?:\\s*${SENTENCE_TRAILERS})?\\s*$`
);

/** The parts of an existing row the boundary rule reads. */
export interface TurnBoundaryRow {
  speakerId: string | null;
  /** Immutable backend membership. Absent only on legacy/keyless data. */
  turnKey?: string | null;
  endMs: number;
  text: string;
  isComplete: boolean;
}

/** The snake/camel wire shapes accepted at the React boundary. */
export interface TurnMembershipValue {
  turn_key?: string | null;
  turnKey?: string | null;
}

const VALID_TURN_KEY = /^turn-[0-9a-f]{32}$/;

/**
 * The exact Rust-owned membership grammar, or `null` for legacy, ambiguous, or
 * hostile input. When both wire aliases are present they must agree exactly;
 * silently preferring either one would let a conflicting browser-bridge value
 * choose React row membership.
 */
export function backendTurnKey(value: TurnMembershipValue | null | undefined): string | null {
  const snakeKey = typeof value?.turn_key === 'string' ? value.turn_key : null;
  const camelKey = typeof value?.turnKey === 'string' ? value.turnKey : null;
  if (snakeKey !== null && camelKey !== null && snakeKey !== camelKey) return null;
  const key = snakeKey ?? camelKey;
  return key !== null && VALID_TURN_KEY.test(key) ? key : null;
}

/**
 * Legacy fallback: true when `speakerId` opens a new row rather than extending
 * `current`. Current-format callers compare backend turn keys instead.
 *
 * A new row starts when the speaker changes, and when the engine stops having
 * an opinion about who is speaking. Neither a pause nor row length ends a turn.
 *
 * `speakerId` must already have been through {@link resolveTurnIdentities}. A
 * raw `null` off a segment is not the same value as "nobody can claim this
 * speech", and this rule cannot tell them apart on its own.
 */
export function opensNewTurn(
  current: TurnBoundaryRow | null,
  speakerId: string | null,
  _startMs: number
): boolean {
  if (!current) return true;
  if (speakerId !== null && current.speakerId !== speakerId) return true;
  // "No acoustic opinion" is not "the same speaker continuing", so it does not
  // join a row that already carries somebody's name.
  //
  // This reverses the rule that stood here, and the reversal was measured
  // rather than argued. The old rule was: an unattributed final continues
  // whatever turn is open, because a null id is attribution not having caught
  // up — the first second or two of every turn on this engine — and treating it
  // as a speaker change was what put live words under "Unknown speaker" and
  // then moved them into the line above (LUM-0205, reported four times). The
  // cost was stated and accepted at the time: those words sit under the current
  // speaker's name before anyone knows they are theirs.
  //
  // That cost turned out to be the defect the owner reported, in three of its
  // four faces. Scored against the AMI words layer, the words a null final
  // carries are frequently *not* the open row's speaker's: B's "Yeah. The main"
  // (finals at 15.00-15.40, 15.40-15.76, 15.76-16.00) rendered inside a row
  // whose majority is D and wore D's id. Row-level counts on the three
  // committed vendor captures: 7 / 2 / 3 rows mixing two people's finals
  // (speechmatics / soniox / elevenlabs), and every one of the six
  // ground-truth interjections the vendors did transcribe was absorbed — ASR
  // recall 2/2, 2/2, 1/2 against row recall 0/2, 0/2, 0/1. Continuing the open
  // row is how all of that happened.
  //
  // The break has to fire only at the edges of an unattributed run, never
  // inside one: consecutive null finals still share a row, because null against
  // null asserts nothing about anybody and splitting there would shatter a
  // single unresolved stretch into a row per final. Hence the `current`
  // speaker test rather than a bare `speakerId === null`.
  //
  // `speakerId` here is the *resolved* identity of the speech, not the raw field
  // off the segment: callers run {@link resolveTurnIdentities} first, and it is
  // what decides whether a hole in attribution counts as "no opinion" at all.
  // Asking this rule with the raw null was measured and it is a defect of its
  // own — see that function.
  if (speakerId === null && current.speakerId !== null) return true;
  // Neither a pause nor length ends a turn any more. A turn is one person
  // talking, and it ends when somebody else starts.
  //
  // Both used to end one, and both produced the same complaint. A 1.5 s pause
  // is crossed constantly mid-thought, so one monologue became several rows
  // each repeating the speaker's name. Length then did the same thing more
  // slowly: "same speaker continuous transcription showing in different lines
  // or sections, instead of one paragraph" (LUM-0207).
  //
  // The length limit was lowered from 360 to 200 for the opposite complaint —
  // one vendor rendering twenty seconds as a wall of text — and that was really
  // about a vendor which commits once at the end, not about paragraph length.
  // Splitting somebody's turn was the wrong lever for it.
  return false;
}

/**
 * Legacy fallback for documents with no turn keys. Current-format grouping
 * never calls this across keyed rows.
 *
 * `speaker_id: null` does not mean "somebody else". It means the engine had no
 * opinion about that span yet, and on this engine that is the first second or
 * two of every turn plus a scatter of word-sized gaps inside one
 * (`live_transcript_buffer.rs:1241` commits before the acoustic window has run).
 * Two different questions get confused if the raw null is handed straight to
 * {@link opensNewTurn}, and both have been shipped in this repository:
 *
 * - Treat the hole as a continuation of whatever row is open and you print the
 *   previous speaker's name over words that are routinely somebody else's. On
 *   the AMI slice, B's "Yeah. The main" (finals 15.00-15.76 s) rendered inside a
 *   row whose majority is D and wore D's id; 7 / 2 / 3 rows on the three
 *   committed captures held two people's finals, and every one of the six
 *   ground-truth interjections the vendors transcribed was absorbed (LUM-0205).
 * - Treat the hole as its own identity unconditionally and one person talking
 *   shatters. Measured on the same captures: 13 / 12 / 8 rendered rows became
 *   34 / 19 / 19, sixteen of speechmatics' twenty-one new rows carried the same
 *   name as the row above them, and the splits landed mid-sentence
 *   ("…basically on off volume" / "up and down channel one two"). That is
 *   LUM-0207, which commit 486040ee had removed, arriving again as the side
 *   effect of fixing the first bullet.
 *
 * The evidence that separates them is what the engine said on *both* sides of
 * the hole:
 *
 * - **The same speaker on both sides** — the hole is bridged and keeps that
 *   speaker. Read what that asserts precisely, because the sentence that stood
 *   here asserted more: it said the hole sits inside one continuous stretch of
 *   one person talking "with nothing else in between, so it is attribution lag".
 *   That is false where it matters most, and the counter-example is the
 *   interjection reported by a reader. Measured in this tree: A's 96.27-98.96 s
 *   turn lands in a hole the engine brackets with B on all three vendors
 *   (speechmatics 96.40-98.00 s, soniox 96.30-97.92 s, elevenlabs
 *   96.26-98.40 s; `before` and `after` both B), so this arm bridges it and A's
 *   words are read under B's name. The row-truth gate prices exactly that: the
 *   absorbing row is impure on every vendor with 6 of A's words inside it
 *   (`92.3-103.4s majority=B minority=A:6` speechmatics, `92.4-103.2s` soniox,
 *   `92.1-103.9s` elevenlabs). What the arm really says is *the engine named
 *   nobody else near this hole* — and two people talking at once is the class it
 *   cannot see, because the engine labelled the interrupted speaker on both
 *   sides of the interruption.
 *
 *   Kept anyway, with that cost, because both alternatives were measured and
 *   both are worse. Separating a hole that one speaker's own finals surround is
 *   the rule that shatters that speaker's turn — the second bullet above, 13 /
 *   12 / 8 rendered rows became 34 / 19 / 19. Giving it its own row under the
 *   neighbour's name (the previous release's answer, applied after grouping)
 *   produced three consecutive rows all reading "Speaker 2" around this very
 *   interjection, which is not a reader telling two people apart. Separating it
 *   honestly needs evidence this layer does not have: the engine's segmentation,
 *   or the promotion gate. It is the same standard
 *   `coalesceTrailingProvisionalTurn` already required of itself
 *   (`previous.speakerId === next.speakerId`), moved to where the finals are.
 * - **Different speakers on either side** — a seam. Adjacency alone does pick a
 *   winner by coin toss, so the hole goes to the side the *size of the hole*
 *   supports: a hole holding more than {@link SEAM_FRAGMENT_MAX_WORDS} words is
 *   the following speaker's, and a hole of one or two words is the preceding
 *   speaker's.
 *
 *   This arm used to claim nobody, and that was measured to be the worst of the
 *   three available answers rather than the safe one. What it asserted: "the
 *   honest answer is a row that claims nobody." Why it was chosen: at a genuine
 *   handoff either neighbour is a guess, and a wrong name is worse than no name.
 *   Why it is now wrong: on the three committed captures **all seven** rows this
 *   arm left unnamed sit directly beside a row naming their own true speaker, so
 *   "nobody" is not a cautious answer there — it is a fourth answer that is wrong
 *   every time. Scored against the AMI word truth by the same metric
 *   `meetingRowTruth.test.ts` uses (a row's truth is the majority truth speaker
 *   over its finals; a cluster's is the majority over every final carrying it),
 *   measured in this tree twice:
 *
 *   | answer for a seam hole | right | wrong |
 *   | --- | --- | --- |
 *   | take the preceding speaker | 3 of 7 | 4 of 7 |
 *   | take the following speaker | 4 of 7 | 3 of 7 |
 *   | claim nobody | **0 of 7** | **7 of 7** |
 *   | this rule, on the hole's word count | **7 of 7** | 0 of 7 |
 *
 *   Why word count is the evidence, and how much of it is fitted. The seven holes
 *   are four distinct moments in the meeting, each seen by one or two vendors:
 *   the handoffs at 15 s and 31 s, where the hole is the *next* speaker's opening
 *   words (4 rows), and the two tails at 109.8 s and 113.2 s, where the hole is
 *   the last word or two of the turn already on screen (3 rows). Those are the
 *   two producers of a hole this engine has, and the module docstring already
 *   named them before anybody scored them: "the first second or two of every turn
 *   plus a scatter of word-sized gaps inside one". So the rule asks which of the
 *   two a hole looks like. Measured here, twice: the tail holes hold 1, 1 and 2
 *   words; the onset holes hold 3, 4, 4 and 5. Any threshold at 3 words
 *   separates all four moments.
 *
 *   Stated plainly because it matters to whoever changes this next: the threshold
 *   is fitted to four measured moments, not derived. The same separation exists
 *   in milliseconds — the tails run 600, 600 and 660 ms, the onsets 680, 1 000,
 *   1 480 and 1 879 ms — and duration was rejected *because* of the margin: 20 ms
 *   between the two groups against a whole word. A form of the test with an
 *   independently justified constant was also measured and is worse: the engine's
 *   1.2 s embedding minimum as the threshold scores 5 of 7, because it sends both
 *   680 ms and 1 000 ms onsets the wrong way. Three other candidates were scored
 *   and none reaches the prior: "the final before the hole did not end its
 *   sentence" 4 of 7, "the hole's own text starts mid-sentence" 4 of 7, "the
 *   longer adjacent run wins" 2 of 7. A fresh capture (plan E4) is the lane that
 *   can widen four moments into enough of them to derive a threshold instead of
 *   fitting one; until it exists, 3 words is the fitted value that beats every
 *   alternative measured here.
 *
 *   What it costs, measured in this tree twice, so it is not sold as free. Naming
 *   a seam hole moves its words out of the row a reader is already looking at,
 *   which is the owner's first complaint. Row rewrites and characters taken off
 *   rows already on screen, speechmatics / soniox / elevenlabs: HEAD 9 / 441,
 *   0 / 0, 1 / 50; claiming nobody 10 / 506, 1 / 13, 1 / 50; this rule 9 / 498,
 *   0 / 0, 1 / 50. Same event count as HEAD, at the same nine frames, and the
 *   extra 57 characters are two of those nine events removing the whole hole
 *   instead of part of it — because the whole hole is the other speaker's.
 * - **Nothing named after it yet** — the live case, every hole's first moment.
 *   It continues the open turn. Chosen against the alternative, and the
 *   alternative was measured rather than argued.
 *
 *   The metric is stated because the number that stood here did not survive one:
 *   it read "9 of the 10 unattributed runs on the speechmatics capture later
 *   prove to belong to the speaker already in the row", and nine is not
 *   obtainable under any reading anybody has been able to reconstruct. What is
 *   measured here, in this tree, is structural and reproducible from the three
 *   captures: take each vendor's settled final list, group consecutive finals
 *   whose raw id is `null` into one run, and ask what this function resolves the
 *   run to. Of **26 runs across the three captures, 22 keep the speaker already
 *   in the row** — 18 bracketed on both sides, 1 with nothing named after, 3
 *   seams the seam arm below reads as fragments — and **4 move to the speaker
 *   named after them**. Per vendor: speechmatics 8 of 10, soniox 4 of 4,
 *   elevenlabs 10 of 12.
 *
 *   So giving every hole its own row from its first frame would show a reader an
 *   "Unknown speaker" row five times for every one whose words really do change
 *   hands, and each of the five then has to either vanish as it merges away —
 *   which is words moving up a line while somebody reads them (LUM-0202) — or
 *   stay as a second row under the same name (LUM-0207). The cost of the choice
 *   made instead is stated rather than hidden: for as long as nothing follows,
 *   those words sit under the open speaker's name, and they move the moment a
 *   different speaker is named after them and the hole is too big to be that
 *   speaker's own tail. One correction beats five flashes.
 * - **Nothing named before it** — the opening of the transcript, or a batch whose
 *   caller had no earlier speaker to seed. There is no turn to continue, so it
 *   stands alone with no name. This arm has no branch of its own — `before` is
 *   simply still `null` — so it is correct by construction and no mutation of
 *   this function can single it out.
 *
 * @param texts each segment's text, positionally aligned with `speakerIds`.
 *
 * Required rather than optional, and it is the seam arm that needs it: how many
 * words a hole holds is the only evidence this layer has for which side of a
 * handoff it belongs to. An optional parameter would have needed a default, and
 * every default available is a measured-worse rule — an absent text reads as a
 * nought-word hole, which is "take the preceding speaker", 3 of 7.
 *
 * @param speakerBefore the last speaker the engine named *before* `speakerIds`
 * begins, for a caller that is resolving a window rather than the whole
 * transcript.
 *
 * Without it a windowed caller silently gets the fourth bullet — "nothing named
 * before it" — at its own first segment, however much history sits behind the
 * window. That is not a hypothetical: `regroupIncrementally` rebuilds from a
 * resume point, and measured against the real modules,
 * `[spk-a "Alpha talk."][null "hole"][spk-a "more alpha."]` resolves to
 * `spk-a, spk-a, spk-a` whole and to `null, spk-a` from `.slice(1)`, which is a
 * different row boundary for the same meeting.
 */
export function resolveTurnIdentities(
  speakerIds: readonly (string | null)[],
  texts: readonly string[],
  speakerBefore: string | null = null
): (string | null)[] {
  const resolved: (string | null)[] = new Array(speakerIds.length).fill(null);
  let before: string | null = speakerBefore;
  let index = 0;
  while (index < speakerIds.length) {
    const own = speakerIds[index] ?? null;
    if (own !== null) {
      resolved[index] = own;
      before = own;
      index++;
      continue;
    }
    // One decision per unattributed *run*, not per segment. The previous shape
    // walked the array backwards to build a next-named lookup and then decided
    // each index on its own; every index inside one run reads the same `before`
    // and the same next-named value, so the two are equivalent — and the run is
    // the unit the word count has to be measured over.
    let end = index;
    while (end + 1 < speakerIds.length && (speakerIds[end + 1] ?? null) === null) end++;
    let after: string | null = null;
    for (let ahead = end + 1; ahead < speakerIds.length; ahead++) {
      const named = speakerIds[ahead] ?? null;
      if (named !== null) {
        after = named;
        break;
      }
    }
    let identity: string | null;
    if (after !== null && before !== null && after !== before) {
      let words = 0;
      for (let member = index; member <= end; member++) {
        words += countSpokenWords(texts[member] ?? '');
      }
      identity = words <= SEAM_FRAGMENT_MAX_WORDS ? before : after;
    } else {
      // Not a seam: bridged, or nothing named after, both of which keep the
      // speaker already in the row; or nothing named before, which has nobody to
      // keep and no evidence to weigh.
      identity = after === null || after === before ? before : null;
    }
    for (let member = index; member <= end; member++) resolved[member] = identity;
    index = end + 1;
  }
  return resolved;
}

/**
 * How many words a seam hole may hold and still be read as the tail of the turn
 * already on screen rather than the opening of the next one.
 *
 * Two, because the three tail holes measured on the committed captures hold one,
 * one and two words and the four onset holes hold three or more. Fitted to those
 * four moments and not derived from anything — the paragraph on the seam arm in
 * {@link resolveTurnIdentities} says how much confidence that is worth and which
 * lane can replace it. Do not move it to make a number move.
 */
export const SEAM_FRAGMENT_MAX_WORDS = 2;

/**
 * Words in a stretch of transcript text.
 *
 * Tokens with no letter or digit do not count, because vendors emit bare
 * punctuation as its own final routinely: the speechmatics capture's 113.24 s
 * hole reads `". Right"`, which is two whitespace tokens and one word.
 *
 * On these three captures the filter changes no outcome — measured: it is the
 * only hole of the seven that holds a punctuation-only token, and counting it
 * would take that hole from one word to two, still inside
 * {@link SEAM_FRAGMENT_MAX_WORDS}. It is here for the case that is not on these
 * captures, a hole whose text is entirely punctuation, where a count of one would
 * be a claim about speech that nobody made.
 */
export function countSpokenWords(text: string): number {
  let words = 0;
  for (const token of text.trim().split(/\s+/)) {
    if (/[\p{L}\p{N}]/u.test(token)) words++;
  }
  return words;
}

/**
 * Break one segment's text into rows at sentence boundaries when it is too long
 * to read as one (LUM-0203).
 *
 * {@link opensNewTurn} can only split *between* segments, which is enough for a
 * vendor that commits often. ElevenLabs commits on detected pauses: measured, it
 * sent 20 partials and a single final over 20 s of speech, so twenty seconds
 * arrived as one segment and rendered as one wall of text. The character limit
 * could not help — it fires only when the current row is complete, and a row
 * that is still growing never is.
 *
 * Splits only at terminal punctuation. A stretch of speech the recogniser never
 * punctuated is returned whole: an over-long row is worse than a readable one,
 * and a row starting mid-clause is worse than both.
 */
export function splitOverlongTurnText(text: string): string[] {
  if (text.length <= LIVE_TURN_MAX_CHARS) return [text];

  const rows: string[] = [];
  let rest = text;

  while (rest.length > LIVE_TURN_MAX_CHARS) {
    // Prefer the last sentence end at or before the limit, so a row is never
    // cut mid-clause and never grows past the limit when it did not have to.
    //
    // When a single sentence is itself longer than the limit there is nothing
    // at or before it, and giving up there abandons the whole split: measured,
    // a 345-character passage produced one row at a 120-character limit and
    // three at 160, because the first sentence ended at 134. Falling forward to
    // the next boundary keeps rows near the limit instead.
    const cut =
      lastSentenceEnd(rest.slice(0, LIVE_TURN_MAX_CHARS)) ||
      firstSentenceEnd(rest, LIVE_TURN_MAX_CHARS);
    if (cut <= 0 || cut >= rest.length) break;
    rows.push(rest.slice(0, cut).trim());
    rest = rest.slice(cut).trimStart();
  }

  if (rest.length > 0) rows.push(rest);
  return rows.length > 0 ? rows : [text];
}

/** Index just past the first terminal punctuation at or after `from`, or 0 if there is none. */
function firstSentenceEnd(text: string, from: number): number {
  for (let index = Math.max(0, from); index < text.length; index++) {
    const character = text[index];
    if (character !== '.' && character !== '!' && character !== '?') continue;
    let end = index + 1;
    const next = text[end];
    if (next === '"' || next === "'" || next === '\u201d' || next === '\u2019') end++;
    return end;
  }
  return 0;
}

/** Index just past the last terminal punctuation in `text`, or 0 if there is none. */
function lastSentenceEnd(text: string): number {
  for (let index = text.length - 1; index >= 0; index--) {
    const character = text[index];
    if (character !== '.' && character !== '!' && character !== '?') continue;
    // Keep a closing quote with the sentence it ends.
    let end = index + 1;
    const next = text[end];
    if (next === '"' || next === "'" || next === '”' || next === '’') end++;
    return end;
  }
  return 0;
}
