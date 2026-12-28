import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import {
  SPEAKER_PALETTE_SIZE,
  type Sentence,
  appendSegmentsToSentences,
  canonicalSpeakerOwnerKey,
  groupIntoSentences,
  groupIntoSentencesWithSpans,
  isAutoHealedSentence,
  mergePartialIntoSentences,
  sentenceIndexAtPlayhead,
  sentenceIndexAtRecapJump,
  speakerColor,
  speakerPaletteSlot,
} from './transcript.js';
import { coalesceTrailingProvisionalTurn, resolveLiveTurnViewState } from './transcriptTailView.js';

function P(
  payload: Partial<TranscriptSegment> & Pick<TranscriptSegment, 'id' | 'text'>
): TranscriptSegment {
  return {
    meeting_id: 'm',
    start_ms: 0,
    end_ms: 0,
    language: null,
    speaker_id: null,
    ...payload,
  };
}

function S(
  partial: Pick<Sentence, 'id' | 'startMs' | 'endMs' | 'text'> & Partial<Sentence>
): Sentence {
  return {
    speakerId: null,
    isComplete: true,
    speakerUpdatedAt: null,
    speakerUpdateReason: null,
    ...partial,
  };
}

describe('sentenceIndexAtPlayhead', () => {
  it('returns null for empty or invalid time', () => {
    expect(sentenceIndexAtPlayhead([], 1000)).toBeNull();
    expect(
      sentenceIndexAtPlayhead([S({ id: 'a', startMs: 0, endMs: 100, text: 'Hi.' })], Number.NaN)
    ).toBeNull();
  });

  it('stays on the earlier overlapping utterance until its end passes', () => {
    const sentences = [
      S({ id: 'a', startMs: 0, endMs: 3000, text: 'First.', isComplete: true }),
      S({ id: 'b', startMs: 2500, endMs: 4000, text: 'Second.', isComplete: true }),
    ];
    expect(sentenceIndexAtPlayhead(sentences, 2600)).toBe(0);
    expect(sentenceIndexAtPlayhead(sentences, 3000)).toBe(0);
    expect(sentenceIndexAtPlayhead(sentences, 3001)).toBe(1);
  });

  it('latest-contained mode advances to the newer overlapping utterance (file playback karaoke)', () => {
    const sentences = [
      S({ id: 'a', startMs: 0, endMs: 3000, text: 'First.', isComplete: true }),
      S({ id: 'b', startMs: 2500, endMs: 4000, text: 'Second.', isComplete: true }),
    ];
    expect(sentenceIndexAtPlayhead(sentences, 2600, 'latest-contained')).toBe(1);
    expect(sentenceIndexAtPlayhead(sentences, 3000, 'latest-contained')).toBe(1);
    expect(sentenceIndexAtPlayhead(sentences, 3001, 'latest-contained')).toBe(1);
  });

  it('falls back to last started sentence in gaps', () => {
    const sentences = [
      S({ id: 'a', startMs: 0, endMs: 1000, text: 'One.', isComplete: true }),
      S({ id: 'b', startMs: 4000, endMs: 5000, text: 'Two.', isComplete: true }),
    ];
    expect(sentenceIndexAtPlayhead(sentences, 2500)).toBe(0);
  });

  it('highlights the first line when playhead is before the first segment start (leading silence)', () => {
    const sentences = [
      S({ id: 'a', startMs: 8000, endMs: 12000, text: 'Hello.', isComplete: true }),
      S({ id: 'b', startMs: 12000, endMs: 15000, text: 'World.', isComplete: true }),
    ];
    expect(sentenceIndexAtPlayhead(sentences, 0)).toBe(0);
    expect(sentenceIndexAtPlayhead(sentences, 4000)).toBe(0);
    expect(sentenceIndexAtPlayhead(sentences, 8000)).toBe(0);
    expect(sentenceIndexAtPlayhead(sentences, 11000)).toBe(0);
  });

  it('does not pin the last sentence when fallback sees duplicate identical start_ms', () => {
    const sentences = [
      S({ id: 'a', startMs: 0, endMs: 1, text: 'First.', isComplete: true }),
      S({ id: 'b', startMs: 0, endMs: 1, text: 'Second.', isComplete: true }),
      S({ id: 'c', startMs: 0, endMs: 1, text: 'Third.', isComplete: true }),
    ];
    expect(sentenceIndexAtPlayhead(sentences, 999)).toBe(0);
  });

  it('uses min span for point-like segments so ticks still match', () => {
    const sentences = [
      S({ id: 'a', startMs: 100, endMs: 100, text: 'Ping.', isComplete: true }),
      S({ id: 'b', startMs: 200, endMs: 500, text: 'Pong.', isComplete: true }),
    ];
    expect(sentenceIndexAtPlayhead(sentences, 120)).toBe(0);
    expect(sentenceIndexAtPlayhead(sentences, 199)).toBe(0);
    expect(sentenceIndexAtPlayhead(sentences, 201)).toBe(1);
  });
});

describe('sentenceIndexAtRecapJump', () => {
  it('advances to the next utterance in gaps where playhead pins the prior row', () => {
    const sentences = [
      S({ id: 'a', startMs: 0, endMs: 1000, text: 'One.', isComplete: true }),
      S({ id: 'b', startMs: 4000, endMs: 5000, text: 'Two.', isComplete: true }),
    ];
    expect(sentenceIndexAtPlayhead(sentences, 2500, 'latest-contained')).toBe(0);
    expect(sentenceIndexAtRecapJump(sentences, 2500)).toBe(1);
  });

  it('uses the next row when t sits just before that row startMs', () => {
    const sentences = [
      S({ id: 'a', startMs: 0, endMs: 1000, text: 'One.', isComplete: true }),
      S({ id: 'b', startMs: 4000, endMs: 5000, text: 'Two.', isComplete: true }),
    ];
    expect(sentenceIndexAtRecapJump(sentences, 3999)).toBe(1);
  });

  it('matches latest-contained when t is inside overlapping windows', () => {
    const sentences = [
      S({ id: 'a', startMs: 0, endMs: 3000, text: 'First.', isComplete: true }),
      S({ id: 'b', startMs: 2500, endMs: 4000, text: 'Second.', isComplete: true }),
    ];
    expect(sentenceIndexAtRecapJump(sentences, 2600)).toBe(1);
    expect(sentenceIndexAtPlayhead(sentences, 2600, 'latest-contained')).toBe(1);
  });

  it('returns the last row when t is past all starts', () => {
    const sentences = [
      S({ id: 'a', startMs: 0, endMs: 1000, text: 'One.', isComplete: true }),
      S({ id: 'b', startMs: 2000, endMs: 3000, text: 'Two.', isComplete: true }),
    ];
    expect(sentenceIndexAtRecapJump(sentences, 99_000)).toBe(1);
  });
});

describe('mergePartialIntoSentences', () => {
  it('returns the input list when there is no partial', () => {
    const finals: Sentence[] = [S({ id: 'a', startMs: 0, endMs: 100, text: 'Hi.' })];
    expect(mergePartialIntoSentences(finals, null)).toBe(finals);
  });

  it('appends partial as a new row when finals is empty', () => {
    const out = mergePartialIntoSentences(
      [],
      P({ id: 'partial:m', text: 'hello', speaker_id: 'spk-1', start_ms: 0, end_ms: 200 })
    );
    expect(out).toHaveLength(1);
    expect(out[0]?.id).toBe('partial:m');
    expect(out[0]?.speakerId).toBe('spk-1');
    expect(out[0]?.text).toBe('hello');
  });

  it('appends partial as a new row when prior sentence is COMPLETE', () => {
    const finals: Sentence[] = [
      S({
        id: 'seg-1',
        startMs: 0,
        endMs: 1000,
        text: 'Hello world.',
        speakerId: 'spk-1',
        isComplete: true,
      }),
    ];
    const out = mergePartialIntoSentences(
      finals,
      P({
        id: 'partial:m',
        text: 'next thought',
        speaker_id: 'spk-1',
        start_ms: 1100,
        end_ms: 1400,
      })
    );
    expect(out).toHaveLength(2);
    expect(out[1]?.id).toBe('partial:m');
    expect(out[1]?.text).toBe('next thought');
  });

  it('keeps committed incomplete final when partial speaker changes', () => {
    const finals: Sentence[] = [
      S({
        id: 'seg-1',
        startMs: 0,
        endMs: 1000,
        text: 'Hello',
        speakerId: 'spk-1',
        isComplete: false,
      }),
    ];
    const out = mergePartialIntoSentences(
      finals,
      P({ id: 'partial:m', text: 'world', speaker_id: 'spk-2', start_ms: 1000, end_ms: 1500 })
    );
    expect(out).toHaveLength(2);
    expect(out[0]?.id).toBe('seg-1');
    expect(out[1]?.id).toBe('partial:m');
    expect(out[1]?.speakerId).toBe('spk-2');
    expect(out[1]?.text).toBe('world');
  });

  it('streams only the uncommitted continuation below the stable final', () => {
    const finals: Sentence[] = [
      S({
        id: 'seg-1',
        startMs: 0,
        endMs: 1000,
        text: 'Hello',
        speakerId: 'spk-1',
        isComplete: false,
      }),
    ];
    const out = mergePartialIntoSentences(
      finals,
      P({ id: 'partial:m', text: 'world', speaker_id: 'spk-1', start_ms: 1000, end_ms: 1500 })
    );
    expect(out).toHaveLength(2);
    expect(out[0]?.id).toBe('seg-1');
    expect(out[0]?.text).toBe('Hello');
    expect(out[1]?.id).toBe('partial:m');
    expect(out[1]?.text).toBe('world');
    expect(out[1]?.endMs).toBe(1500);
  });

  it('keeps a partial pending when the provider has not assigned its speaker', () => {
    const finals: Sentence[] = [
      S({
        id: 'seg-1',
        startMs: 0,
        endMs: 1000,
        text: 'Hello.',
        speakerId: 'spk-1',
        isComplete: true,
      }),
      S({
        id: 'seg-2',
        startMs: 1100,
        endMs: 2000,
        text: 'There.',
        speakerId: null,
        isComplete: true,
      }),
    ];
    const out = mergePartialIntoSentences(
      finals,
      P({ id: 'partial:m', text: 'continuing', speaker_id: null })
    );
    expect(out).toHaveLength(3);
    expect(out[2]?.speakerId).toBeNull();
  });

  it('marks tail sentence complete when partial text ends a sentence', () => {
    const finals: Sentence[] = [
      S({
        id: 'seg-1',
        startMs: 0,
        endMs: 1000,
        text: 'Hello',
        speakerId: 'spk-1',
        isComplete: false,
      }),
    ];
    const out = mergePartialIntoSentences(
      finals,
      P({ id: 'partial:m', text: 'world.', speaker_id: 'spk-1' })
    );
    expect(out).toHaveLength(2);
    expect(out[0]?.isComplete).toBe(false);
    expect(out[1]?.isComplete).toBe(true);
  });

  it('ignores empty / whitespace-only partials', () => {
    const finals: Sentence[] = [S({ id: 'a', startMs: 0, endMs: 100, text: 'Hi.' })];
    const out = mergePartialIntoSentences(finals, P({ id: 'partial:m', text: '   ' }));
    expect(out).toBe(finals);
  });
});

describe('appendSegmentsToSentences', () => {
  it('returns the previous reference when no new segments arrive', () => {
    const prev: Sentence[] = [S({ id: 'a', startMs: 0, endMs: 100, text: 'Hi.' })];
    expect(appendSegmentsToSentences(prev, [])).toBe(prev);
  });

  it('produces the same grouping as a full re-group when applied incrementally', () => {
    const segs: TranscriptSegment[] = [
      P({ id: 's1', text: 'Hello there', speaker_id: 'sp1', start_ms: 0, end_ms: 500 }),
      P({ id: 's2', text: 'how are you', speaker_id: 'sp1', start_ms: 500, end_ms: 1000 }),
      P({ id: 's3', text: 'doing today.', speaker_id: 'sp1', start_ms: 1000, end_ms: 1500 }),
      P({ id: 's4', text: 'I am fine.', speaker_id: 'sp2', start_ms: 1500, end_ms: 2000 }),
      P({ id: 's5', text: 'Thanks for asking.', speaker_id: 'sp2', start_ms: 2000, end_ms: 2500 }),
    ];
    let acc: Sentence[] = [];
    for (const seg of segs) acc = appendSegmentsToSentences(acc, [seg]);
    expect(acc).toEqual(groupIntoSentences(segs));
  });

  it('starts a new sentence when speaker changes mid-utterance', () => {
    const seed: Sentence[] = [
      S({
        id: 'a',
        startMs: 0,
        endMs: 500,
        text: 'Lets eat',
        speakerId: 'sp1',
        isComplete: false,
      }),
    ];
    const out = appendSegmentsToSentences(seed, [
      P({ id: 'b', text: 'Hi I am Bob.', speaker_id: 'sp2', start_ms: 500, end_ms: 1000 }),
    ]);
    expect(out).toHaveLength(2);
    expect(out[1]?.speakerId).toBe('sp2');
    expect(out[1]?.text).toBe('Hi I am Bob.');
  });

  it('does not mutate the previous tail sentence in place', () => {
    const tail: Sentence = S({
      id: 'a',
      startMs: 0,
      endMs: 500,
      text: 'Hello',
      speakerId: 'sp1',
      isComplete: false,
    });
    const seed: Sentence[] = [tail];
    const next = appendSegmentsToSentences(seed, [
      P({ id: 'b', text: 'world.', speaker_id: 'sp1', start_ms: 500, end_ms: 1000 }),
    ]);
    expect(tail.text).toBe('Hello');
    expect(next).toHaveLength(1);
    expect(next[0]?.text).toBe('Hello world.');
    expect(next[0]?.isComplete).toBe(true);
  });

  it('keeps punctuated Speechmatics word finals in one stable speaker turn', () => {
    const segs = [
      P({ id: 's1', text: "It's", speaker_id: 'sp1', start_ms: 0, end_ms: 1040 }),
      P({ id: 's2', text: 'actually.', speaker_id: 'sp1', start_ms: 1040, end_ms: 1840 }),
      P({ id: 's3', text: 'The next step', speaker_id: 'sp1', start_ms: 1840, end_ms: 2920 }),
    ];

    const grouped = groupIntoSentences(segs);
    expect(grouped).toHaveLength(1);
    expect(grouped[0]?.id).toBe('s1');
    expect(grouped[0]?.text).toBe("It's actually. The next step");
  });

  it('keeps the same speaker in one turn across a real pause', () => {
    const grouped = groupIntoSentences([
      P({ id: 's1', text: 'First thought.', speaker_id: 'sp1', start_ms: 0, end_ms: 1000 }),
      P({ id: 's2', text: 'After the pause.', speaker_id: 'sp1', start_ms: 2800, end_ms: 3500 }),
    ]);
    // One row, not two: the pause is inside the turn, and the text of both
    // segments belongs to it (LUM-0207).
    expect(grouped.map((row) => row.id)).toEqual(['s1']);
    expect(grouped[0]?.text).toBe('First thought. After the pause.');
  });

  it('keeps a long speaker turn as one turn (LUM-0207)', () => {
    const longSentence = `${'word '.repeat(75).trim()}.`;
    const grouped = groupIntoSentences([
      P({ id: 's1', text: longSentence, speaker_id: 'sp1', start_ms: 0, end_ms: 10_000 }),
      P({
        id: 's2',
        text: 'A new paragraph.',
        speaker_id: 'sp1',
        start_ms: 10_100,
        end_ms: 11_000,
      }),
    ]);
    // One turn: length no longer ends one (LUM-0207).
    expect(grouped.map((row) => row.id)).toEqual(['s1']);
  });
});

/**
 * A hole in attribution gets a row of its own when the engine's own words on
 * either side of it disagree about who was talking, and not otherwise.
 *
 * `s2`/`s3` are B's words in the AMI slice (truth turns at 15.00-15.76 s), and
 * before any of this work they rendered inside D's row carrying D's id.
 *
 * ## What these tests used to assert, and why that was wrong
 *
 * Four of them pinned the unconditional version: *every* unattributed final
 * opened a row, whatever surrounded it. `opens its own row instead of continuing
 * the named turn on screen` expected `['Long stretch by D.', 'Yeah. The main']`
 * from a fixture with nothing after the hole; `gives the row back its own name
 * when the speaker resumes, without merging` expected
 * `[[spk-d,'Long stretch by D.'], [null,'Yeah. The main'], [spk-d,'Anyway.']]`,
 * i.e. D's own turn broken into two D rows with an unnamed one wedged between.
 *
 * They were chosen because the *opposite* unconditional rule had just been
 * measured as the cause of three of the four defects the owner reported: 7 / 2 /
 * 3 rows holding two people's finals and every transcribed interjection
 * absorbed. That much was right. What was wrong is that "a hole is nobody's" was
 * applied with no reference to what the engine said around it, and the cost was
 * measured on the same three captures: 13 / 12 / 8 rendered rows became
 * 34 / 19 / 19, sixteen of speechmatics' twenty-one new rows repeated the name
 * of the row above them, and the splits landed mid-sentence. That is LUM-0207,
 * the defect the owner reported twice and commit f6e78ecf removed, arriving back
 * as the side effect of fixing the other three.
 *
 * Both errors are one error: reading `speaker_id: null` as a claim about
 * identity in either direction. `resolveTurnIdentities` reads it as the absence
 * of a claim, and lets the finals around it settle the question.
 */
describe('an unattributed final', () => {
  const dThenHole = () => [
    P({ id: 's1', text: 'Long stretch by D.', speaker_id: 'spk-d', start_ms: 0, end_ms: 15_000 }),
    P({ id: 's2', text: 'Yeah.', speaker_id: null, start_ms: 15_000, end_ms: 15_400 }),
    P({ id: 's3', text: 'The main', speaker_id: null, start_ms: 15_400, end_ms: 15_760 }),
  ];
  /** The AMI shape: the hole is the seam between D finishing and B starting. */
  const seam = () => [
    ...dThenHole(),
    P({
      id: 's4',
      text: 'the main stuff anyway.',
      speaker_id: 'spk-b',
      start_ms: 16_000,
      end_ms: 20_000,
    }),
  ];
  /** The same hole inside one person's continuous talk. */
  const bracketed = () => [
    ...dThenHole(),
    P({ id: 's4', text: 'Anyway.', speaker_id: 'spk-d', start_ms: 15_760, end_ms: 17_000 }),
  ];

  /**
   * Inverted, and this is the run's redirect.
   *
   * The two assertions here used to be `['Long stretch by D.', 'Yeah. The main',
   * 'the main stuff anyway.']` — three rows, the middle one claiming nobody — and
   * `grouped[1]?.speakerId` `toBeNull()`.
   *
   * Why they were chosen: at a genuine handoff either neighbour is a guess, and a
   * row wearing the wrong person's name is worse than a row wearing none.
   *
   * Why they are now wrong: nobody had scored "claim nobody" against the truth
   * layer. When somebody did, all seven rows the rule left unnamed on the three
   * committed captures turned out to sit directly beside a row naming their own
   * true speaker, so the cautious answer was wrong seven times out of seven where
   * taking the following speaker is right four times and taking the preceding one
   * three. The rule now picks the side the hole's size supports; the table and
   * what is fitted about it are in `resolveTurnIdentities`.
   */
  it('joins the following speaker’s row when the hole is more than a fragment', () => {
    const grouped = groupIntoSentences(seam());
    expect(
      grouped.map((row) => [row.speakerId, row.text]),
      'a three-word hole at a handoff is the next speaker’s opening words'
    ).toEqual([
      ['spk-d', 'Long stretch by D.'],
      ['spk-b', 'Yeah. The main the main stuff anyway.'],
    ]);
  });

  it('joins the preceding speaker’s row when the hole is a one- or two-word fragment', () => {
    // The other arm, and the one that keeps the first from being "name every
    // hole after whatever follows it": the three tail holes measured on the
    // captures hold one, one and two words, and their words are the *preceding*
    // speaker's on all three.
    const fragment = [
      P({ id: 's1', text: 'Long stretch by D.', speaker_id: 'spk-d', start_ms: 0, end_ms: 15_000 }),
      P({ id: 's2', text: 'right.', speaker_id: null, start_ms: 15_000, end_ms: 15_600 }),
      P({
        id: 's3',
        text: 'My granddad.',
        speaker_id: 'spk-b',
        start_ms: 15_600,
        end_ms: 18_000,
      }),
    ];
    expect(groupIntoSentences(fragment).map((row) => [row.speakerId, row.text])).toEqual([
      ['spk-d', 'Long stretch by D. right.'],
      ['spk-b', 'My granddad.'],
    ]);
  });

  it('shares one row with the unattributed finals next to it', () => {
    // The break belongs at the edges of an unresolved run, never inside it.
    // Splitting between two nulls would assert nothing about anybody and would
    // shatter one unresolved stretch into a row per vendor final — on
    // Speechmatics, which finalizes word by word, that is a row per word.
    //
    // Two rows, not the three this asserted while a seam claimed nobody: the run
    // now carries `spk-b` and so does `s4`, so the run's row and the following
    // speaker's row are the same row. A split inside the run would show up here
    // as a third row, which is what this is guarding.
    const grouped = groupIntoSentences(seam());
    expect(grouped).toHaveLength(2);
    expect(grouped[1]?.id, 'the run’s row is keyed on the first segment in it').toBe('s2');
  });

  it('stays inside one turn when the same speaker is named on both sides', () => {
    // The inversion. One person talking is one row, however many word-sized
    // holes the acoustic window left inside it: the engine named D immediately
    // before and immediately after with nothing in between, so the hole is
    // attribution lag and not a second voice. Breaking here is what turned one
    // monologue into four timestamped fragments on the speechmatics capture.
    expect(groupIntoSentences(bracketed()).map((row) => [row.speakerId, row.text])).toEqual([
      ['spk-d', 'Long stretch by D. Yeah. The main Anyway.'],
    ]);
  });

  it('continues the open turn while nothing has been named after it', () => {
    // The live case, and the one where there is no evidence yet: these words
    // arrived, the engine has said nothing about them, and no later final exists
    // to settle it. They continue D's turn, so they are transiently under D's
    // name — and they separate the moment a different speaker is named after
    // them, which is what the `seam` tests above assert.
    //
    // The alternative was measured on the three captures rather than argued, and
    // the number that stood here was one of this run's withdrawn ones — it read
    // "nine of the ten unattributed runs on the speechmatics capture", and nine
    // is not obtainable under any reading anybody has reconstructed. Re-derived
    // in this tree, twice, from each vendor's settled final list: of 26
    // unattributed runs across the three captures, 22 resolve to the speaker
    // already in the row (speechmatics 8 of 10, soniox 4 of 4, elevenlabs 10 of
    // 12) and 4 move to the speaker named after them. So giving the hole its own
    // row on arrival makes a reader watch an "Unknown speaker" row appear five
    // times for every one whose words really change hands, and each of the five
    // then either vanishes as it merges away or stays as a second row under the
    // same name. One correction beats five flashes.
    expect(groupIntoSentences(dThenHole()).map((row) => [row.speakerId, row.text])).toEqual([
      ['spk-d', 'Long stretch by D. Yeah. The main'],
    ]);
  });

  it('lands in the same row whether it arrives incrementally or in one pass', () => {
    // The property LUM-0191 exists for: `appendSegmentsToSentences` and
    // `groupIntoSentences` must not answer the boundary question differently, or
    // a phrase sits at the end of one line while it is in flight and drops onto
    // its own line when the final commits.
    //
    // This compares two implementations of the *committed* path, so it cannot
    // see the live tail. `transcriptTailView.liveCommittedAgreement.test.ts`
    // asks that question, and it has to: an earlier version of this unit passed
    // every test in this block while the running app reflowed on the commonest
    // live shape there is.
    const segments = bracketed();
    let incremental: Sentence[] = [];
    for (const segment of segments) incremental = appendSegmentsToSentences(incremental, [segment]);
    expect(incremental).toEqual(groupIntoSentences(segments));
  });

  it('cannot take a hole back out of a row it has already continued', () => {
    // Stated as an assertion rather than left as a silent difference, because it
    // is the one place the two committed implementations disagree and a reader
    // deserves to find out here rather than from a caption.
    //
    // `appendSegmentsToSentences` is append-only: when `s2`/`s3` arrive there is
    // no `s4` yet, so they continue D's row, and the next call cannot unpick a
    // row it has already handed out. `groupIntoSentences` is given the whole
    // array and re-judges, so it reads the hole as B's opening words. Nothing in
    // the app calls the append helper — the live path is `regroupIncrementally`,
    // which regroups the tail region and therefore does re-judge — and that is
    // why this difference is tolerable here and would not be if it ever became
    // the live path.
    const segments = seam();
    let incremental: Sentence[] = [];
    for (const segment of segments) incremental = appendSegmentsToSentences(incremental, [segment]);
    expect(incremental.map((row) => [row.speakerId, row.text])).toEqual([
      ['spk-d', 'Long stretch by D. Yeah. The main'],
      ['spk-b', 'the main stuff anyway.'],
    ]);
    // Two, not the three this asserted while a seam claimed nobody: the one-pass
    // grouper gives the hole to `spk-b`, so the hole and `s4` share one row. The
    // difference from the append helper is the same difference — who the hole's
    // words are read under — measured on the name rather than on the row count.
    expect(
      groupIntoSentences(segments).map((row) => row.speakerId),
      'the one-pass grouper sees the seam the append helper could not'
    ).toEqual(['spk-d', 'spk-b']);
  });

  it('re-judges the hole once the whole batch is in hand', () => {
    // The same seam inside a single call is not a limitation: identities resolve
    // over the batch before any row is opened.
    const grouped = appendSegmentsToSentences([], seam());
    expect(grouped.map((row) => [row.speakerId, row.text])).toEqual([
      ['spk-d', 'Long stretch by D.'],
      ['spk-b', 'Yeah. The main the main stuff anyway.'],
    ]);
  });
});

/**
 * The third grouping parameter, which no caller passes yet.
 *
 * `establishedBreaks` can keep a break that has already been drawn; nothing
 * could stop a *new* break opening inside a row a reader was already reading,
 * which is the measured D1-A defect. `establishedMembership` is that missing
 * half, and these tests fix its shape so the incremental grouper can be given
 * one without editing `transcript.ts`.
 */
describe('groupIntoSentencesWithSpans, given the row each segment already sits in', () => {
  // The hole has to be at a *seam* for any of this to be reachable, and it has
  // to hold more than a fragment or the seam rule keeps it in the open row
  // without any help from this parameter. Hence `joined it later on`: four words,
  // so `resolveTurnIdentities` reads it as `spk-b`'s opening words.
  //
  // The fixture has been repaired twice for the same reason and the reason is
  // worth keeping. It began as `[spk-d "Established row.", null "joined it"]`, a
  // hole with nothing named after it, which stopped opening a break at all when a
  // hole started continuing the open turn; naming `spk-b` after it restored the
  // question. It then stopped opening one again when the seam rule started
  // reading a two-word hole as the preceding speaker's own tail. Lengthening the
  // hole restores it a second time. Nothing about the parameter's contract
  // changed on either occasion.
  const late = () => [
    P({ id: 's1', text: 'Established row.', speaker_id: 'spk-d', start_ms: 0, end_ms: 4_000 }),
    P({ id: 's2', text: 'joined it later on', speaker_id: null, start_ms: 4_000, end_ms: 5_400 }),
    P({ id: 's3', text: 'And then B.', speaker_id: 'spk-b', start_ms: 5_400, end_ms: 7_000 }),
  ];

  /**
   * Inverted, and it is a finding rather than a repair: this parameter can no
   * longer suppress anything.
   *
   * What it asserted: `[[spk-d, 'Established row. joined it'], [spk-b, 'And then
   * B.']]` — membership holding an unattributed segment inside the row a reader
   * is already looking at, against a break the identity rule wanted.
   *
   * Why it was chosen: `establishedBreaks` keeps a break that has already been
   * drawn and cannot stop a new one opening inside a rendered row, which is the
   * measured D1-A defect; this was the missing half.
   *
   * Why it is now wrong. `heldByOpenRow` suppresses a break only when the
   * segment's *resolved* identity does not contradict the row it would join —
   * `turnSpeakerId === null || openSpeakerId === turnSpeakerId` — and after the
   * seam rule there is no input left that satisfies both that clause and a break.
   * A hole now resolves to the open row's own speaker (no break to suppress), or
   * to the speaker named after it (a contradiction, which this guard must refuse),
   * or to `null` only when nothing at all was named before it — and with nothing
   * named before, no row carrying a name is open, so `opensNewTurn` does not break
   * either. So the suppression is unreachable by construction.
   *
   * Asserted as inertness rather than deleted, because the parameter is the shape
   * a future unit would reach for and this is the note it needs: the two guards in
   * `heldByOpenRow` are still right, and it is the resolution rule that closed the
   * door. If that rule changes again, re-derive this before assuming the map does
   * anything.
   */
  it('can no longer hold an unattributed segment in the row it is rendered inside', () => {
    const withMap = groupIntoSentencesWithSpans(late(), undefined, new Map([[1, 's1']]));
    const withoutMap = groupIntoSentencesWithSpans(late(), undefined);
    expect(withMap.sentences.map((row) => [row.speakerId, row.text])).toEqual([
      ['spk-d', 'Established row.'],
      ['spk-b', 'joined it later on And then B.'],
    ]);
    expect(
      withMap.sentences.map((row) => [row.speakerId, row.text]),
      'membership changed the rendering, so the suppression is reachable after all'
    ).toEqual(withoutMap.sentences.map((row) => [row.speakerId, row.text]));
  });

  it('breaks anyway once the segment carries somebody else’s name', () => {
    // The trade this parameter must never make. Holding a segment steady is
    // worth a lot; it is not worth printing one person's words under another
    // person's name, which is the defect the break rule was changed to stop.
    const resolved = late();
    resolved[1] = P({
      id: 's2',
      text: 'joined it',
      speaker_id: 'spk-b',
      start_ms: 4_000,
      end_ms: 4_400,
    });
    const held = groupIntoSentencesWithSpans(resolved, undefined, new Map([[1, 's1']]));
    expect(held.sentences.map((row) => [row.speakerId, row.text])).toEqual([
      ['spk-d', 'Established row.'],
      ['spk-b', 'joined it And then B.'],
    ]);
  });

  it('yields to a break already drawn at the same segment', () => {
    const held = groupIntoSentencesWithSpans(late(), new Set([1]), new Map([[1, 's1']]));
    // Two rows, not the three this asserted while a seam claimed nobody, and the
    // reason is worth stating rather than just re-pinning: the hole now carries
    // `spk-b`, so `s3` continues the hole's row instead of opening a third. On
    // this fixture the drawn break therefore lands exactly where the identity rule
    // wanted one anyway, and the map is not what produces the row. The case where
    // a drawn break is *not* wanted by the identity rule — a bracketed hole — is
    // pinned by `gives a break already drawn over a bracketed hole the speaker the
    // evidence names` below, and that is where the parameter's reachability lives.
    expect(held.sentences.map((row) => row.text)).toEqual([
      'Established row.',
      'joined it later on And then B.',
    ]);
    // This asserted `toBeNull()`, and the property it was guarding is unchanged: a
    // sticky break must not resurrect the name of the row above. `spk-b` is that
    // property holding, not failing — it is the resolved identity of the speech in
    // the row, and `spk-d` is the value that would mean inheritance came back.
    expect(held.sentences[1]?.speakerId, 'a sticky break must not resurrect inheritance').toBe(
      'spk-b'
    );
  });

  it('ignores membership naming a row that is not the one open', () => {
    // This asserted three rows, because a seam claiming nobody broke twice. It is
    // kept rather than dropped even though it now says the same thing as
    // `can no longer hold an unattributed segment…` above: the two pin different
    // inputs — a map naming the open row and a map naming a different one — and a
    // later resolution rule could make them differ again. If it does, the
    // difference belongs in whichever of the two it shows up in.
    const held = groupIntoSentencesWithSpans(late(), undefined, new Map([[1, 'some-other-row']]));
    expect(held.sentences.map((row) => [row.speakerId, row.text])).toEqual([
      ['spk-d', 'Established row.'],
      ['spk-b', 'joined it later on And then B.'],
    ]);
  });

  /**
   * The break membership may suppress is judged on the *resolved* identity, so
   * the test that suppresses it has to be judged on the same value.
   *
   * It was not. `heldByOpenRow` read the raw `speaker_id` field while the break
   * it suppresses is decided by `resolveTurnIdentities`, so the two clauses were
   * answering different questions. When the pre-pass resolves a hole to X and the
   * open row is Y, `speaker_id === null` was still true, membership still
   * suppressed the break, and X's words joined Y's row and were read under Y's
   * name — the absorption this whole change exists to stop, arriving through the
   * one parameter that is supposed to be the conservative half. Nothing could
   * reach it while no caller passed the map, which is why it shipped.
   *
   * The fixture needs the empty final, and that is the point rather than a
   * contrivance. The pre-pass's left-hand state is the last final the engine
   * *named*; a row's name is the resolved identity of the final that opened it.
   * For those two to disagree, a named final has to not open a row, and the only
   * final that does not open a row is one carrying no text — which
   * `groupIntoSentencesWithSpans` skips explicitly and vendors do emit.
   */
  it('breaks anyway when the resolved identity contradicts the row membership names', () => {
    const bracketed = [
      P({ id: 's1', text: 'Y is talking.', speaker_id: 'spk-y', start_ms: 0, end_ms: 4_000 }),
      P({ id: 's2', text: '   ', speaker_id: 'spk-x', start_ms: 4_000, end_ms: 4_100 }),
      P({ id: 's3', text: 'joined it', speaker_id: null, start_ms: 4_100, end_ms: 4_400 }),
      P({ id: 's4', text: 'And X again.', speaker_id: 'spk-x', start_ms: 4_400, end_ms: 6_000 }),
    ];
    const held = groupIntoSentencesWithSpans(bracketed, undefined, new Map([[2, 's1']]));
    expect(held.sentences.map((row) => [row.speakerId, row.text])).toEqual([
      ['spk-y', 'Y is talking.'],
      ['spk-x', 'joined it And X again.'],
    ]);
  });

  /**
   * The other side of the same coin, and the reason a sticky break can now carry
   * a name at all: what the row asserts is the resolved identity of the speech in
   * it, not the name of the row above.
   *
   * `yields to a break already drawn at the same segment` above pins the seam
   * case — different speakers either side, nobody can claim it, and a drawn break
   * must not resurrect the neighbour's name. This pins the case that made the
   * live pane disagree with a reload: the same drawn break over a hole the
   * engine's own finals bracket. The row stays where the reader is looking at it
   * (LUM-0202) and says who was talking, which is what a reload says.
   */
  it('gives a break already drawn over a bracketed hole the speaker the evidence names', () => {
    const bracketed = [
      P({ id: 's1', text: 'D is talking.', speaker_id: 'spk-d', start_ms: 0, end_ms: 4_000 }),
      P({ id: 's2', text: 'and on', speaker_id: null, start_ms: 4_000, end_ms: 4_400 }),
      P({ id: 's3', text: 'and on.', speaker_id: 'spk-d', start_ms: 4_400, end_ms: 6_000 }),
    ];
    expect(
      groupIntoSentencesWithSpans(bracketed).sentences.map((row) => [row.speakerId, row.text]),
      'without a drawn break this is one row, which is what a reload renders'
    ).toEqual([['spk-d', 'D is talking. and on and on.']]);
    expect(
      groupIntoSentencesWithSpans(bracketed, new Set([1])).sentences.map((row) => [
        row.speakerId,
        row.text,
      ])
    ).toEqual([
      ['spk-d', 'D is talking.'],
      ['spk-d', 'and on and on.'],
    ]);
  });
});

describe('resolveLiveTurnViewState', () => {
  it('does not append an unresolved trailing final to the previous speaker', () => {
    const confirmed = S({
      id: 'turn-1',
      text: 'It will be moderated by NBC anchor Lester',
      speakerId: 'sp1',
      startMs: 18_000,
      endMs: 45_000,
    });
    const provisional = S({
      id: 'word-holt',
      text: 'Holt',
      speakerId: null,
      startMs: 44_700,
      endMs: 45_300,
    });

    expect(
      coalesceTrailingProvisionalTurn([confirmed, provisional], (speakerId) => speakerId == null)
    ).toEqual([confirmed, provisional]);
  });

  // Inverted. The old assertion was a single row,
  // `objectContaining({ speakerId: 'speaker-1', startMs: 0, endMs: 12_000, text:
  // 'Board. And we do not have many items . Uh , and I might be able to do
  // one.' })` — the three rows merged into speaker-1's.
  //
  // Why it was chosen: the row above has not finished a sentence, so the
  // unresolved words are the middle of a split utterance, and left apart they
  // render as a row reading ". Uh" and another starting with a comma. Merging
  // repaired that and was argued to relocate nothing, because all three rows were
  // held to be one person's utterance (LUM-0202, LUM-0134).
  //
  // Why it is now wrong: the repair is real but this is not the layer that can
  // make it. Merging asserts that the unresolved words are speaker-1's, and
  // nothing here checked that — on the committed vendor captures the words in an
  // unattributed final are routinely somebody else's. `resolveTurnIdentities`
  // makes the same judgement on the vendor finals, where the engine's opinion on
  // *both* sides of the hole is visible, so this shape never reaches the fold
  // (asserted in `provisionalCoalesce.test.ts`) and the fold no longer guesses
  // for the shapes that do.
  it('leaves rows alone, because merging asserts whose words they are', () => {
    const first = S({
      id: 'first',
      speakerId: 'speaker-1',
      startMs: 0,
      endMs: 6_000,
      text: 'Board. And we do not have many items',
      // Production derives this from the text, and "many items" has no terminal
      // punctuation. It matters here: an unfinished row means the unresolved
      // words continue it, which is what makes merging the repair rather than a
      // relocation (LUM-0202).
      isComplete: false,
    });
    const unresolved = S({
      id: 'unresolved',
      speakerId: null,
      startMs: 6_000,
      endMs: 7_000,
      text: '. Uh',
    });
    const continuation = S({
      id: 'continuation',
      speakerId: 'speaker-1',
      startMs: 7_000,
      endMs: 12_000,
      text: ', and I might be able to do one.',
    });

    expect(
      coalesceTrailingProvisionalTurn(
        [first, unresolved, continuation],
        (speakerId) => speakerId == null
      )
    ).toEqual([first, unresolved, continuation]);
  });

  it('does not guess ownership for an unresolved handoff between different speakers', () => {
    const first = S({
      id: 'first',
      speakerId: 'speaker-2',
      startMs: 70_000,
      endMs: 75_000,
      text: 'A whole sentence from the first speaker.',
      isComplete: true,
    });
    const unresolved = S({
      id: 'unresolved',
      speakerId: null,
      startMs: 75_000,
      endMs: 76_000,
      text: "That's",
      isComplete: false,
    });
    const next = S({
      id: 'next',
      speakerId: 'speaker-1',
      startMs: 76_000,
      endMs: 80_000,
      text: 'so I guess the next.',
      isComplete: true,
    });

    expect(
      coalesceTrailingProvisionalTurn([first, unresolved, next], (speakerId) => speakerId == null)
    ).toEqual([first, unresolved, next]);
  });

  it('does not guess a speaker for a long unresolved run', () => {
    const first = S({
      id: 'first',
      speakerId: 'speaker-1',
      startMs: 0,
      endMs: 1_000,
      text: 'The first speaker finished.',
    });
    const unresolved = S({
      id: 'unresolved',
      speakerId: null,
      startMs: 1_000,
      endMs: 6_000,
      text: 'This long passage has no trustworthy speaker evidence.',
    });
    const next = S({
      id: 'next',
      speakerId: 'speaker-2',
      startMs: 6_000,
      endMs: 7_000,
      text: 'The second speaker started.',
    });

    expect(
      coalesceTrailingProvisionalTurn([first, unresolved, next], (speakerId) => speakerId == null)
    ).toEqual([first, unresolved, next]);
  });

  it('keeps the active final and its partial suffix in the same stable row', () => {
    const finals = [
      S({
        id: 'turn-1',
        text: 'Committed words.',
        speakerId: 'sp1',
        startMs: 0,
        endMs: 1000,
      }),
    ];
    const state = resolveLiveTurnViewState(
      finals,
      P({ id: 'partial:m', text: 'new words', speaker_id: 'sp1', start_ms: 1000, end_ms: 1500 })
    );

    expect(state.kind).toBe('append');
    if (state.kind === 'append') {
      expect(state.hideTrailingFinal).toBe(true);
      expect(state.sentence.id).toBe('turn-1');
      expect(state.sentence.text).toBe('Committed words. new words');
      expect(state.committedPrefixText).toBe('Committed words.');
    }
  });

  it('keeps a forward Speechmatics hypothesis in the current row until attribution finalizes', () => {
    const finals = [
      S({
        id: 'turn-1',
        text: 'The debate will take place',
        speakerId: 'sp1',
        startMs: 18_000,
        endMs: 37_000,
        // Production derives this from the text: `groupIntoSentences` sets
        // `isComplete` from terminal punctuation, and "take place" has none.
        // The helper's `true` default described a row this sentence cannot be,
        // and an untimed hypothesis only joins a turn that is still open.
        isComplete: false,
      }),
    ];
    const state = resolveLiveTurnViewState(
      finals,
      P({
        id: 'partial:m',
        text: 'for 90 minutes',
        speaker_id: 'provisional-cluster',
        start_ms: 0,
        end_ms: 39_000,
      })
    );

    expect(state).toMatchObject({
      kind: 'append',
      hideTrailingFinal: true,
      sentence: {
        id: 'turn-1',
        speakerId: 'sp1',
        text: 'The debate will take place for 90 minutes',
      },
    });
  });

  it('keeps the active final in the tail lane between partial updates', () => {
    const final = S({
      id: 'turn-1',
      text: 'Committed words.',
      speakerId: 'sp1',
      startMs: 0,
      endMs: 1000,
    });
    const state = resolveLiveTurnViewState([final], null);
    expect(state).toMatchObject({
      kind: 'append',
      hideTrailingFinal: true,
      sentence: { id: 'turn-1', text: 'Committed words.' },
    });
  });

  it('drops a stale partial once its time range is already finalized', () => {
    const final = S({
      id: 'turn-1',
      text: 'Committed words.',
      speakerId: 'sp1',
      startMs: 0,
      endMs: 1500,
    });
    const state = resolveLiveTurnViewState(
      [final],
      P({ id: 'partial:m', text: 'words.', speaker_id: 'sp1', start_ms: 1000, end_ms: 1500 })
    );
    expect(state).toMatchObject({
      kind: 'append',
      hideTrailingFinal: true,
      sentence: { id: 'turn-1', text: 'Committed words.' },
    });
  });

  it('drops an untimed stale speaker echo even when the current turn is incomplete', () => {
    const finals = [
      S({
        id: 'old-provisional',
        text: 'Earlier hypothesis',
        speakerId: 'cluster-pending',
        startMs: 40_000,
        endMs: 41_000,
      }),
      S({
        id: 'turn-2',
        text: 'Confirmed current turn',
        speakerId: 'sp2',
        startMs: 41_000,
        endMs: 50_000,
        isComplete: false,
      }),
    ];
    const state = resolveLiveTurnViewState(
      finals,
      P({
        id: 'partial:m',
        text: 'stale echo',
        speaker_id: 'cluster-pending',
        start_ms: 0,
        end_ms: 0,
      })
    );

    expect(state).toMatchObject({
      kind: 'append',
      hideTrailingFinal: true,
      sentence: { id: 'turn-2', text: 'Confirmed current turn' },
    });
  });
});

describe('speakerPaletteSlot', () => {
  it('spreads the first meeting speakers across distant hue slots', () => {
    const firstEight = [0, 1, 2, 3, 4, 5, 6, 7].map(speakerPaletteSlot);
    expect(firstEight).toEqual([0, 11, 22, 3, 14, 25, 6, 17]);
    expect(new Set(firstEight).size).toBe(8);
  });

  it('visits every palette slot once before repeating', () => {
    const slots = Array.from({ length: SPEAKER_PALETTE_SIZE }, (_, i) => speakerPaletteSlot(i));
    expect(new Set(slots).size).toBe(SPEAKER_PALETTE_SIZE);
  });
});

describe('speakerColor', () => {
  it('maps adjacent speakers in order to distinct CSS palette vars', () => {
    const order = ['sp-a', 'sp-b', 'sp-c', 'sp-d'];
    const lineColors = order.map((id) => speakerColor(id, order).lineStyle.color);
    expect(lineColors).toEqual([
      'var(--lumen-speaker-line-0)',
      'var(--lumen-speaker-line-11)',
      'var(--lumen-speaker-line-22)',
      'var(--lumen-speaker-line-3)',
    ]);
    expect(new Set(lineColors).size).toBe(4);
  });
});

describe('canonicalSpeakerOwnerKey', () => {
  it('uses a linked profile, otherwise a namespaced cluster, and never invents unknown ownership', () => {
    const identities = new Map([['cluster-a', 'profile:known']]);

    expect(canonicalSpeakerOwnerKey('cluster-a', identities)).toBe('profile:known');
    expect(canonicalSpeakerOwnerKey('cluster-b', identities)).toBe('speaker:cluster-b');
    expect(canonicalSpeakerOwnerKey(null, identities)).toBeNull();
  });
});

/**
 * Who a keyed row is named for (LUM-0225).
 *
 * A rendered row is the Rust turn ledger's row: membership is the immutable
 * `turn_key`, and no rule in `transcriptTurns.ts` is consulted for any of it —
 * measured on the three committed captures, every final carries a valid key
 * (264 / 59 / 61 of 264 / 59 / 61), and distinct keys equal rendered rows
 * (15 / 39 / 19). So the only question this layer still answers about a keyed
 * row is what name to print on it, and until now the answer was "whichever
 * member final carries the newest `speaker_updated_at`".
 *
 * That is one final outvoting all the others. Measured on the speechmatics
 * capture, row 0.0-19.2 s holds 41 finals: 30 attributed to one cluster and one
 * — "don't", at 18.92-19.16 s, the next person starting to talk — attributed to
 * a second. That one's timestamp is the newest, so nineteen seconds of one
 * person's speech printed the other person's name. Four rows on
 * speechmatics and one on elevenlabs were named by a minority final that way,
 * and across the 501-frame replay a reader watched a row change whose name it
 * printed 8 times.
 *
 * The rule below is the plurality of the row's own attributed finals. It is
 * about *who to name*, never about where a row starts or ends, so it cannot
 * move a boundary: absorption (LUM-0205) and shattering (LUM-0207) are both
 * out of its reach by construction, and the captures confirm it — rendered rows
 * 15 / 39 / 19 and rows-per-monologue-span unchanged to the decimal.
 *
 * Two alternatives were measured on the same captures and both are worse.
 * Keeping the name the turn opened with ("first named member") is what the
 * contract literally asks for, and it is wrong wherever a turn opens on a stray
 * final of the previous speaker: speechmatics 74.8-83.6 s opens with a single
 * final of the outgoing speaker and then holds 17 of the incoming one, so it
 * would print the wrong name permanently. Scored end to end it took row-recall from
 * 2/2 to 1/2 on speechmatics — a regression on the metric this whole run
 * exists to move. Leaving the newest-timestamp rule alone is the shipped
 * defect. Plurality regressed nothing measured.
 */
describe('a keyed row is named for the speaker most of its finals carry', () => {
  const keyed = (suffix: string) => `turn-${suffix.repeat(32).slice(0, 32)}`;

  it('does not let one late final rename the whole turn it landed in', () => {
    const turn = keyed('a');
    const segments = [
      P({
        id: 's1',
        text: 'One.',
        speaker_id: 'sp-majority',
        turn_key: turn,
        start_ms: 0,
        end_ms: 6_000,
        speaker_updated_at: 100,
      }),
      P({
        id: 's2',
        text: 'Two.',
        speaker_id: 'sp-majority',
        turn_key: turn,
        start_ms: 6_000,
        end_ms: 12_000,
        speaker_updated_at: 200,
      }),
      P({
        id: 's3',
        text: "Don't.",
        speaker_id: 'sp-interrupter',
        turn_key: turn,
        start_ms: 12_000,
        end_ms: 12_300,
        speaker_updated_at: 300,
      }),
    ];

    const rows = groupIntoSentences(segments);
    expect(rows).toHaveLength(1);
    expect(rows[0]?.speakerId).toBe('sp-majority');
  });

  it('names the turn for its plurality even when the majority arrives last', () => {
    const turn = keyed('b');
    const rows = groupIntoSentences([
      P({
        id: 's1',
        text: 'Stray.',
        speaker_id: 'sp-stray',
        turn_key: turn,
        start_ms: 0,
        end_ms: 400,
        speaker_updated_at: 100,
      }),
      P({
        id: 's2',
        text: 'I was thinking',
        speaker_id: 'sp-owner',
        turn_key: turn,
        start_ms: 400,
        end_ms: 3_000,
        speaker_updated_at: 200,
      }),
      P({
        id: 's3',
        text: 'on the same lines.',
        speaker_id: 'sp-owner',
        turn_key: turn,
        start_ms: 3_000,
        end_ms: 6_000,
        speaker_updated_at: 300,
      }),
    ]);

    expect(rows).toHaveLength(1);
    expect(rows[0]?.speakerId).toBe('sp-owner');
  });

  it('still gives an unattributed turn its first name, which is not a rename', () => {
    const turn = keyed('c');
    const rows = groupIntoSentences([
      P({ id: 's1', text: 'Words', turn_key: turn, start_ms: 0, end_ms: 500 }),
      P({
        id: 's2',
        text: 'nobody had claimed.',
        speaker_id: 'sp-late',
        turn_key: turn,
        start_ms: 500,
        end_ms: 1_000,
        speaker_updated_at: 400,
      }),
    ]);

    expect(rows).toHaveLength(1);
    expect(rows[0]?.speakerId).toBe('sp-late');
  });

  it('follows a manual correction, which restamps every final in the row', () => {
    const turn = keyed('d');
    const rows = groupIntoSentences([
      P({
        id: 's1',
        text: 'One.',
        speaker_id: 'sp-corrected',
        turn_key: turn,
        start_ms: 0,
        end_ms: 500,
        speaker_updated_at: 900,
        speaker_update_reason: 'manual_sentence_assign',
      }),
      P({
        id: 's2',
        text: 'Two.',
        speaker_id: 'sp-corrected',
        turn_key: turn,
        start_ms: 500,
        end_ms: 1_000,
        speaker_updated_at: 900,
        speaker_update_reason: 'manual_sentence_assign',
      }),
    ]);

    expect(rows[0]?.speakerId).toBe('sp-corrected');
    expect(rows[0]?.speakerUpdateReason).toBe('manual_sentence_assign');
  });

  it('names a row the same way arriving one final at a time as regrouped whole', () => {
    const turn = keyed('e');
    const segments = [
      P({
        id: 's1',
        text: 'Stray.',
        speaker_id: 'sp-stray',
        turn_key: turn,
        start_ms: 0,
        end_ms: 400,
        speaker_updated_at: 100,
      }),
      P({
        id: 's2',
        text: 'I was thinking',
        speaker_id: 'sp-owner',
        turn_key: turn,
        start_ms: 400,
        end_ms: 3_000,
        speaker_updated_at: 200,
      }),
      P({
        id: 's3',
        text: 'on the same lines.',
        speaker_id: 'sp-owner',
        turn_key: turn,
        start_ms: 3_000,
        end_ms: 6_000,
        speaker_updated_at: 300,
      }),
    ];

    let live: Sentence[] = [];
    for (const segment of segments) live = appendSegmentsToSentences(live, [segment]);

    expect(live.map((row) => row.speakerId)).toEqual(
      groupIntoSentences(segments).map((row) => row.speakerId)
    );
    expect(live[0]?.speakerId).toBe('sp-owner');
  });
});

describe('isAutoHealedSentence (LUM-0101 G2)', () => {
  it('flags every automatic engine-heal reason', () => {
    for (const reason of [
      'acoustic_relabel_heal',
      'voice_library_wire_redirect',
      'voice_library_overlap_redirect',
      'print_overlap_consolidation',
    ]) {
      expect(
        isAutoHealedSentence(
          S({ id: 'a', startMs: 0, endMs: 1, text: 'x', speakerUpdateReason: reason })
        )
      ).toBe(true);
    }
  });

  it('does NOT flag manual user corrections (the user made those — no surprise to reveal)', () => {
    for (const reason of [
      'manual_merge',
      'manual_line_speaker',
      'manual_live',
      'manual_meeting_speaker_reassign',
      'assign_to_voice_profile',
    ]) {
      expect(
        isAutoHealedSentence(
          S({ id: 'a', startMs: 0, endMs: 1, text: 'x', speakerUpdateReason: reason })
        )
      ).toBe(false);
    }
  });

  it('does not flag a row that was never speaker-corrected', () => {
    expect(
      isAutoHealedSentence(
        S({ id: 'a', startMs: 0, endMs: 1, text: 'x', speakerUpdateReason: null })
      )
    ).toBe(false);
  });

  it("flags the live row attributor's corrections but not its first answer", () => {
    const flagged = (reason: string) =>
      isAutoHealedSentence(
        S({ id: 'a', startMs: 0, endMs: 1, text: 'x', speakerUpdateReason: reason })
      );
    expect(flagged('local_row_relabel')).toBe(true);
    expect(flagged('local_row_merge')).toBe(true);
    expect(flagged('local_row_attribution')).toBe(false);
  });
});
