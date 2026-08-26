import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { groupIntoSentences } from './transcript.js';
import { resolveLiveTurnViewState, tailPrefixCount } from './transcriptTailView.js';

const TURN_A = 'turn-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';
const TURN_C = 'turn-cccccccccccccccccccccccccccccccc';
const TURN_BRIEF = 'turn-ffffffffffffffffffffffffffffffff';

/**
 * The live tail and the **one-pass** committed grouper, on the same words.
 *
 * `transcriptTailView.reflow.test.ts` already asks this question, and it is a
 * good test, but it builds its committed side with `appendSegmentsToSentences`.
 * That helper is append-only: it cannot take a hole in attribution back out of a
 * row it has already continued. `groupIntoSentences` is handed the whole array
 * and re-judges, and it is what a reload, `SessionDetail` and every re-group run.
 * So the two committed implementations do not answer identically in every case,
 * and a guard built only on the append one is blind in exactly the place this
 * unit changed.
 *
 * That blindness is not hypothetical. The unit before this one shipped a live
 * tail and a committed path that disagreed about the commonest live shape there
 * is — a timed partial with no resolved speaker — and every test it added passed,
 * because they all compared two implementations of the committed path with each
 * other. This file exists so that cannot happen quietly again.
 *
 * The comparison: render the in-flight words through the live caption path, then
 * commit exactly those words as the provider's final and group the whole
 * transcript from scratch. Different row index means the reader watched their
 * words move (LUM-0191).
 */

function segment(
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

interface Scenario {
  name: string;
  /** Committed finals, as the vendor sent them. */
  finals: TranscriptSegment[];
  /** The in-flight hypothesis. */
  partial: TranscriptSegment;
}

/** Row the in-flight words render on, live. */
function liveRow(finals: TranscriptSegment[], partial: TranscriptSegment): number {
  const grouped = groupIntoSentences(finals);
  const tail = resolveLiveTurnViewState(grouped, partial);
  if (tail.kind === 'none') return -1;
  return tailPrefixCount(grouped, tail);
}

/** Row the same words land on once the provider commits them and everything regroups. */
function committedRow(finals: TranscriptSegment[], partial: TranscriptSegment): number {
  const committed = groupIntoSentences([...finals, { ...partial, id: 'final-of-partial' }]);
  return committed.length - 1;
}

const dTalking = (isComplete: boolean) =>
  segment({
    id: 'f1',
    text: isComplete ? 'Long stretch by D.' : 'Long stretch by D',
    speaker_id: 'spk-d',
    start_ms: 0,
    end_ms: 15_000,
  });

const SCENARIOS: Scenario[] = [
  {
    // The shape the engine produces at the start of every new voice (LUM-0192),
    // and the one the previous unit got wrong in both directions at once.
    name: 'a timed partial with no resolved speaker, after an unfinished turn',
    finals: [dTalking(false)],
    partial: segment({ id: 'p', text: 'Yeah. The main', start_ms: 15_000, end_ms: 15_760 }),
  },
  {
    name: 'a timed partial with no resolved speaker, after a finished turn',
    finals: [dTalking(true)],
    partial: segment({ id: 'p', text: 'Yeah. The main', start_ms: 15_000, end_ms: 15_760 }),
  },
  {
    name: 'an untimed partial with no resolved speaker, after an unfinished turn',
    finals: [dTalking(false)],
    partial: segment({ id: 'p', text: 'Yeah. The main' }),
  },
  {
    name: 'an untimed partial with no resolved speaker, after a finished turn',
    finals: [dTalking(true)],
    partial: segment({ id: 'p', text: 'Yeah. The main' }),
  },
  {
    name: 'a timed partial naming a different speaker',
    finals: [dTalking(false)],
    partial: segment({
      id: 'p',
      text: 'no I disagree',
      speaker_id: 'spk-b',
      start_ms: 15_100,
      end_ms: 16_000,
    }),
  },
  {
    name: 'a timed partial naming the same speaker',
    finals: [dTalking(false)],
    partial: segment({
      id: 'p',
      text: 'and another thing',
      speaker_id: 'spk-d',
      start_ms: 15_100,
      end_ms: 16_000,
    }),
  },
  {
    // A hole that the committed transcript has already separated, because a
    // different speaker was named after it. The live tail must still agree.
    name: 'a partial arriving after a hole the transcript has already separated',
    finals: [
      dTalking(true),
      segment({ id: 'f2', text: 'Yeah. The main', start_ms: 15_000, end_ms: 15_760 }),
      segment({
        id: 'f3',
        text: 'the main stuff anyway.',
        speaker_id: 'spk-b',
        start_ms: 16_000,
        end_ms: 20_000,
      }),
    ],
    partial: segment({
      id: 'p',
      text: 'I mean',
      speaker_id: 'spk-b',
      start_ms: 20_100,
      end_ms: 21_000,
    }),
  },
  {
    name: 'an unattributed partial arriving after a separated hole',
    finals: [
      dTalking(true),
      segment({ id: 'f2', text: 'Yeah. The main', start_ms: 15_000, end_ms: 15_760 }),
      segment({
        id: 'f3',
        text: 'the main stuff anyway.',
        speaker_id: 'spk-b',
        start_ms: 16_000,
        end_ms: 20_000,
      }),
    ],
    partial: segment({ id: 'p', text: 'and symbols', start_ms: 20_100, end_ms: 21_000 }),
  },
];

describe('the live tail and the one-pass committed grouper agree on the row', () => {
  for (const scenario of SCENARIOS) {
    it(scenario.name, () => {
      const live = liveRow(scenario.finals, scenario.partial);
      const committed = committedRow(scenario.finals, scenario.partial);
      expect(
        live,
        `these words render on live row ${live} and commit onto row ${committed}, so the reader watches them move the moment the provider finalizes them`
      ).toBe(committed);
    });
  }

  it('covers a partial with no resolved speaker, which is the shape that regressed', () => {
    // The capability guard. Every scenario above could be rewritten into
    // something the tail path handles trivially, and then this file would pass
    // while saying nothing.
    expect(
      SCENARIOS.filter((scenario) => (scenario.partial.speaker_id ?? null) === null).length
    ).toBeGreaterThanOrEqual(4);
  });
});

describe('current-format partial/final membership', () => {
  it('uses one row key from opening partial through final and owner repair', () => {
    const partial = segment({
      id: 'partial',
      text: 'A brief answer',
      turn_key: TURN_BRIEF,
      start_ms: 1_000,
      end_ms: 1_700,
    });
    const live = resolveLiveTurnViewState([], partial);
    expect(live.kind).toBe('append');
    if (live.kind !== 'append') throw new Error('expected live membership row');
    expect(live.sentence.id).toBe(TURN_BRIEF);

    const committed = groupIntoSentences([
      { ...partial, id: 'final', speaker_id: 'speaker-c', speaker_updated_at: 10 },
    ]);
    expect(committed).toHaveLength(1);
    expect(committed[0]).toMatchObject({
      id: TURN_BRIEF,
      turnKey: TURN_BRIEF,
      speakerId: 'speaker-c',
      text: 'A brief answer',
    });

    const healed = groupIntoSentences([
      { ...partial, id: 'final', speaker_id: 'speaker-d', speaker_updated_at: 20 },
    ]);
    expect(healed[0]).toMatchObject({
      id: TURN_BRIEF,
      turnKey: TURN_BRIEF,
      speakerId: 'speaker-d',
      text: 'A brief answer',
    });
  });

  it('keeps a following membership in a separate row even when its owner is unresolved', () => {
    const finals = [
      segment({
        id: 'final-a',
        text: 'Speaker A is talking.',
        speaker_id: 'speaker-a',
        turn_key: TURN_A,
        start_ms: 0,
        end_ms: 1_000,
      }),
    ];
    const partial = segment({
      id: 'partial',
      text: 'brief interruption',
      turn_key: TURN_C,
      start_ms: 1_000,
      end_ms: 1_600,
    });
    const grouped = groupIntoSentences(finals);
    const live = resolveLiveTurnViewState(grouped, partial);
    expect(live.kind).toBe('append');
    if (live.kind !== 'append') throw new Error('expected separate live row');
    expect(tailPrefixCount(grouped, live)).toBe(1);
    expect(live.sentence).toMatchObject({
      id: TURN_C,
      turnKey: TURN_C,
      speakerId: null,
    });

    const committed = groupIntoSentences([...finals, { ...partial, id: 'final-c' }]);
    expect(committed.map((row) => row.id)).toEqual([TURN_A, TURN_C]);
  });
});
