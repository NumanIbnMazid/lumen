import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { EMPTY_GROUPING_CACHE, regroupIncrementally } from './incrementalGrouping.js';
import { type Sentence, groupIntoSentences, groupIntoSentencesWithSpans } from './transcript.js';
import { resolveTurnIdentities } from './transcriptTurns.js';

/**
 * LUM-0191 — a heal must not rebuild the whole transcript, and must not change
 * what the transcript says.
 *
 * Two properties, and both are needed. Equivalence: the incremental result is
 * exactly what a full regroup produces, or the user sees one transcript live and
 * a different one after reloading. Identity: sentences before the change are the
 * same objects, or every caption on screen reconciles while they are reading it.
 */

function segment(
  id: string,
  startMs: number,
  speakerId: string | null,
  text: string
): TranscriptSegment {
  return {
    id,
    meeting_id: 'm',
    start_ms: startMs,
    end_ms: startMs + 1_000,
    text,
    language: 'en',
    speaker_id: speakerId,
  };
}

const BASE: TranscriptSegment[] = [
  segment('a', 0, 'sp1', 'First turn.'),
  segment('b', 3_000, 'sp2', 'Second turn.'),
  segment('c', 6_000, 'sp1', 'Third turn.'),
  segment('d', 9_000, 'sp3', 'Fourth turn.'),
  segment('e', 12_000, 'sp2', 'Fifth turn.'),
];

function primed(segments: TranscriptSegment[] = BASE) {
  return regroupIncrementally(EMPTY_GROUPING_CACHE, segments);
}

function shape(sentences: { id: string; speakerId: string | null; text: string }[]) {
  return sentences.map((s) => [s.id, s.speakerId, s.text]);
}

describe('incremental grouping (LUM-0191)', () => {
  it('matches a full regroup when a middle row heals to another speaker', () => {
    const healed = BASE.map((s) => (s.id === 'c' ? { ...s, speaker_id: 'sp3' } : s));
    const cache = regroupIncrementally(primed(), healed);
    // Against the same drawn breaks. Since LUM-0207 removed the pause clause,
    // sticky breaks are load-bearing rather than incidental: a plain regroup has
    // no memory of which rows were already on screen and merges what the
    // incremental path correctly keeps apart.
    expect(shape(cache.sentences)).toEqual(
      shape(groupIntoSentencesWithSpans(healed, new Set(cache.firstSegmentIndex)).sentences)
    );
  });

  /**
   * Contract change, LUM-0202. This test previously required the opposite: a
   * heal that made `c` match its neighbour had to *merge* the two rows, and the
   * row count had to drop. That merge is the defect the owner reported from a
   * live Speechmatics session — words appear under an unknown speaker, then jump
   * up into the previous line when attribution resolves.
   *
   * A row keeps its place and takes the new name. Relabelling in place is now
   * the required behaviour, not the thing a correct cache had to avoid.
   */
  it('relabels a healed row in place instead of merging it into its neighbour', () => {
    const healed = BASE.map((s) =>
      s.id === 'c' ? { ...s, speaker_id: 'sp2', start_ms: 4_100, end_ms: 5_100 } : s
    );
    const cache = regroupIncrementally(primed(), healed);

    expect(cache.sentences.length, 'a drawn row was dissolved').toBe(BASE.length);
    const relabelled = cache.sentences.find((sentence) => sentence.text === 'Third turn.');
    expect(relabelled?.speakerId, 'the row kept its place but not its new name').toBe('sp2');
    // Neighbours are untouched: nothing was absorbed in either direction.
    expect(cache.sentences.map((sentence) => sentence.text)).toEqual(
      BASE.map((segment) => segment.text)
    );
  });

  it('agrees with a full regroup that is given the same drawn breaks', () => {
    const healed = BASE.map((s) =>
      s.id === 'c' ? { ...s, speaker_id: 'sp2', start_ms: 4_100, end_ms: 5_100 } : s
    );
    const cache = regroupIncrementally(primed(), healed);
    const full = groupIntoSentencesWithSpans(healed, new Set(cache.firstSegmentIndex));
    expect(shape(cache.sentences)).toEqual(shape(full.sentences));
  });

  it('keeps the object identity of every sentence before the change', () => {
    const before = primed();
    const healed = BASE.map((s) => (s.id === 'd' ? { ...s, speaker_id: 'sp1' } : s));
    const after = regroupIncrementally(before, healed);

    expect(after.sentences[0]).toBe(before.sentences[0]);
    expect(after.sentences[1]).toBe(before.sentences[1]);
    expect(after.sentences[3]).not.toBe(before.sentences[3]);
  });

  it('matches a full regroup when finals simply append', () => {
    const grown = [...BASE, segment('f', 15_000, 'sp1', 'Sixth turn.')];
    const cache = regroupIncrementally(primed(), grown);
    expect(shape(cache.sentences)).toEqual(shape(groupIntoSentences(grown)));
  });

  it('matches a full regroup after an append and then a heal inside it', () => {
    const grown = [...BASE, segment('f', 15_000, 'sp1', 'Sixth turn.')];
    const appended = regroupIncrementally(primed(), grown);
    const healed = grown.map((s) => (s.id === 'e' ? { ...s, speaker_id: 'sp3' } : s));
    const cache = regroupIncrementally(appended, healed);
    expect(shape(cache.sentences)).toEqual(
      shape(groupIntoSentencesWithSpans(healed, new Set(cache.firstSegmentIndex)).sentences)
    );
  });

  it('matches a full regroup when the first row itself heals', () => {
    const healed = BASE.map((s) => (s.id === 'a' ? { ...s, speaker_id: 'sp9' } : s));
    const cache = regroupIncrementally(primed(), healed);
    expect(shape(cache.sentences)).toEqual(shape(groupIntoSentences(healed)));
  });
});

/**
 * The live pane against the transcript a reload rebuilds — and deliberately not
 * against a full regroup handed the live path's own breaks.
 *
 * Every equivalence case above compares `regroupIncrementally` with
 * `groupIntoSentencesWithSpans(…, new Set(cache.firstSegmentIndex))`. That is the
 * right comparison for the cache's bookkeeping and the wrong one for the
 * question a reader asks, because it hands the reference implementation the
 * incremental path's own answer about where rows begin. Any disagreement about
 * *why* a row starts is cancelled on both sides, and the two agree by
 * construction. Two units in this run added a guard of that shape and both
 * stayed green through a live-versus-committed defect.
 *
 * `SessionDetail.tsx:913` calls `groupIntoSentences(finalSegments)` — one pass,
 * no established breaks. That is what the meeting looks like after a reload, and
 * it is the only honest reference for the live path.
 *
 * ## What must agree, and what may differ
 *
 * Row counts may differ, and that is chosen, not tolerated: a break already drawn
 * on screen survives a heal (LUM-0202), so the live pane can hold a row a fresh
 * one-pass regroup would have merged. Undoing that is words moving up a line
 * while somebody reads them, which is the defect LUM-0202 closed.
 *
 * **Who each word is read under may not differ.** A row that says "Speaker 1"
 * live and a reload that says the same words were somebody else — or nobody — is
 * LUM-0205's family and the owner's first complaint. So these tests score the
 * word → rendered-speaker mapping, which is blind to where rows break and exact
 * about who is credited.
 */
describe('the live pane and the transcript a reload rebuilds agree about who spoke', () => {
  /** Every word in order, tagged with the speaker the row it lands in carries. */
  function wordOwners(sentences: Sentence[]): string[] {
    return sentences.flatMap((sentence) =>
      sentence.text
        .split(/\s+/)
        .filter(Boolean)
        .map((word) => `${word}=${sentence.speakerId ?? 'NOBODY'}`)
    );
  }

  /** Feed the frames the way the store does, one transcript update at a time. */
  function replayLive(frames: TranscriptSegment[][]) {
    let cache = EMPTY_GROUPING_CACHE;
    for (const frame of frames) cache = regroupIncrementally(cache, frame);
    return cache;
  }

  const ONE = segment('a', 0, 'sp1', 'One.');
  // Three spoken words across the run, deliberately: the seam rule reads a hole
  // of one or two words as the tail of the turn already open and only a longer one
  // as the next speaker's opening words, so a two-word run would never be drawn as
  // a separate row at all and none of these cases would reach a resume point
  // inside a hole. The single-word variant has its own case below.
  const HOLE = segment('b', 1_000, null, 'two and');
  const UNRESOLVED = segment('c', 2_000, null, 'three.');
  const FOUR = segment('d', 3_000, 'sp2', 'four.');

  /**
   * The shape this file had no fixture for, and the reason the defect was
   * invisible: an unattributed final that has already been drawn as its own row,
   * and *then* becomes one person's own speech.
   *
   * While `three.` is unattributed the engine has named sp1 before the hole and
   * sp2 after it, so the hole is a seam, and a three-word seam is read as sp2's
   * opening words and drawn as sp2's row. The ordinary `null → id` late
   * attribution (165 of them on the speechmatics capture, 2 on elevenlabs) then
   * names `three.` sp1, and the same hole is now bracketed by sp1 on both sides —
   * one person's sentence with a gap in attribution, which a reload renders as one
   * row under their name.
   *
   * Measured before the fix, with these exact frames: the live pane rendered
   * `sp1 "One." / NOBODY "two" / sp1 "three."` where the reload rendered
   * `sp1 "One. two three."`. Two independent reviewers reproduced it and neither
   * this file nor `transcriptTailView.liveCommittedAgreement.test.ts` could see
   * it — that file compares the *partial* lane, this one cancelled the
   * disagreement out.
   */
  it('names a hole the same way live and after a reload, once attribution brackets it', () => {
    const beforeAttribution = [ONE, HOLE, UNRESOLVED, FOUR];
    const afterAttribution = [ONE, HOLE, { ...UNRESOLVED, speaker_id: 'sp1' }, FOUR];

    // The fixture has to contain the shape, or a green here is a statement about
    // the fixture. Two conditions: the seam really was drawn as its own row at
    // the hole, and the late attribution really does close the hole.
    //
    // The first condition used to be spelled "a row claiming nobody". It is now
    // spelled as the break: what matters for a resume point inside a hole is that
    // a row *starts* at the hole, and after the redirect that row carries sp2's
    // name instead of no name.
    const drawn = replayLive([beforeAttribution]);
    expect(
      shape(drawn.sentences),
      'the first frame did not draw a row starting at the hole, so nothing here is at a resume point inside a hole'
    ).toEqual([
      ['a', 'sp1', 'One.'],
      ['b', 'sp2', 'two and three. four.'],
    ]);
    expect(
      resolveTurnIdentities(
        afterAttribution.map((s) => s.speaker_id ?? null),
        afterAttribution.map((s) => s.text)
      )[1],
      'the late attribution did not leave the hole bracketed by one speaker'
    ).toBe('sp1');

    const live = replayLive([beforeAttribution, afterAttribution]);
    const reload = groupIntoSentences(afterAttribution);

    expect(
      wordOwners(live.sentences),
      'the live pane credits a word to somebody a reload does not'
    ).toEqual(wordOwners(reload));
    // Stated so the difference that remains is the chosen one and not a
    // regression hiding behind the assertion above: the drawn row survives, so
    // the live pane holds three rows where a reload holds two. If a future change
    // makes these equal by merging, LUM-0202 is back and `captionRowStability`
    // is where it shows up.
    expect(shape(live.sentences)).toEqual([
      ['a', 'sp1', 'One.'],
      ['b', 'sp1', 'two and three.'],
      ['d', 'sp2', 'four.'],
    ]);
    expect(shape(reload)).toEqual([
      ['a', 'sp1', 'One. two and three.'],
      ['d', 'sp2', 'four.'],
    ]);
  });

  /**
   * Inverted. The other half of the case above, and what stops the fix from being
   * "name every hole after whatever follows it": the same frames, with the late
   * attribution naming the *other* speaker, so the hole is still a seam
   * afterwards.
   *
   * What this asserted: that both surfaces leave the remaining seam claiming
   * nobody, `[b, null, 'two']` live and after a reload, and that the 4 / 1 / 2
   * unnamed rows on the three committed captures depended on it staying true.
   *
   * Why it was chosen: a hole with different speakers either side is where a
   * handoff happened, and either neighbour is a guess.
   *
   * Why it is now wrong: those 4 / 1 / 2 rows were then scored against the AMI
   * word truth and every one of the seven sat beside a row naming its own true
   * speaker, so "nobody" was wrong seven times out of seven. `two and` is a
   * two-word remainder once `three.` is sp2's, which the seam rule reads as the
   * tail of sp1's own turn — so what both surfaces must now agree about is the
   * *name*, not the absence of one. The property this test exists for is
   * unchanged and is the first assertion: live and reload credit every word to
   * the same speaker.
   */
  it('gives a fragment seam the same speaker on both surfaces', () => {
    const beforeAttribution = [ONE, HOLE, UNRESOLVED, FOUR];
    const afterAttribution = [ONE, HOLE, { ...UNRESOLVED, speaker_id: 'sp2' }, FOUR];

    expect(
      resolveTurnIdentities(
        afterAttribution.map((s) => s.speaker_id ?? null),
        afterAttribution.map((s) => s.text)
      )[1],
      'the fixture no longer holds a seam the preceding speaker keeps, so it cannot test one'
    ).toBe('sp1');

    const live = replayLive([beforeAttribution, afterAttribution]);
    const reload = groupIntoSentences(afterAttribution);

    expect(wordOwners(live.sentences)).toEqual(wordOwners(reload));
    expect(
      live.sentences.filter((sentence) => sentence.speakerId === null).map((s) => s.text),
      'a row claims nobody, which no arm of the rule should now produce here'
    ).toEqual([]);
    // Row counts differ here too, and for the same chosen reason: a row was drawn
    // at `two and` while `three.` was unattributed, and that break survives the
    // attribution (LUM-0202). No word changes hands.
    expect(shape(live.sentences)).toEqual([
      ['a', 'sp1', 'One.'],
      ['b', 'sp1', 'two and'],
      ['c', 'sp2', 'three. four.'],
    ]);
    expect(shape(reload)).toEqual([
      ['a', 'sp1', 'One. two and'],
      ['c', 'sp2', 'three. four.'],
    ]);
  });

  /**
   * The arm that still claims nobody, kept because removing the only test that
   * asserted an unnamed row would leave it unpinned: a hole with nothing named
   * before it at all. There is no turn to continue and no evidence to weigh, so
   * the row stands alone with no name — and a reload says the same.
   */
  it('still claims nobody when nothing was named before the hole', () => {
    const frames = [[segment('h', 0, null, 'opening words nobody claimed'), FOUR]];
    const live = replayLive(frames);
    expect(shape(live.sentences)).toEqual([
      ['h', null, 'opening words nobody claimed'],
      ['d', 'sp2', 'four.'],
    ]);
    expect(shape(groupIntoSentences(frames[0] as TranscriptSegment[]))).toEqual(
      shape(live.sentences)
    );
  });

  /**
   * The correctness review's own repro, kept as its own case because it needs no
   * late attribution at all — only a resume point that lands inside a hole. It is
   * the narrowest statement of the defect: the pre-pass reads what the engine
   * said on both sides of a hole, and a slice starting at the hole has thrown the
   * left side away.
   */
  it('resolves a hole at the resume point from what came before the resume point', () => {
    const long = segment('x', 0, 'spk-a', 'Alpha talk.');
    const hole = segment('y', 1_000, null, 'hole');
    const more = segment('z', 2_000, null, 'more alpha.');
    const other = segment('w', 3_000, 'spk-b', 'Beta talk.');

    // Draw the seam first, so the rebuild resumes at `hole`.
    const frames = [
      [long, hole, more, other],
      [long, hole, { ...more, speaker_id: 'spk-a' }, other],
    ];
    const live = replayLive(frames);
    const reload = groupIntoSentences(frames[1] as TranscriptSegment[]);

    expect(wordOwners(live.sentences)).toEqual(wordOwners(reload));
    expect(
      live.sentences.map((sentence) => sentence.speakerId),
      'a row in the live pane claims nobody where the reload names spk-a'
    ).not.toContain(null);
  });
});
