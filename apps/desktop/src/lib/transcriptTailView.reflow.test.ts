import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { type Sentence, appendSegmentsToSentences } from './transcript.js';
import { resolveLiveTurnViewState, tailPrefixCount } from './transcriptTailView.js';

/**
 * LUM-0191 — words must not move between lines.
 *
 * The guard is a comparison, not a snapshot. For each scenario we render the
 * in-flight words through the live caption path, then commit exactly those
 * words as the provider's final and group them the way the transcript does.
 * If the words occupy a different row index in the two results, the user would
 * have watched them jump. That is the whole defect, expressed once.
 */

function partialSegment(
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

function sentence(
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

/** Row index the in-flight words render on, live. */
function liveRowIndex(finals: Sentence[], partial: TranscriptSegment): number {
  const tail = resolveLiveTurnViewState(finals, partial);
  if (tail.kind === 'none') return -1;
  return tailPrefixCount(finals, tail);
}

/** Row index the same words land on once the provider commits them. */
function committedRowIndex(finals: Sentence[], partial: TranscriptSegment): number {
  const committed = appendSegmentsToSentences(finals, [
    {
      ...partial,
      id: 'final-of-partial',
    },
  ]);
  return committed.length - 1;
}

interface Scenario {
  name: string;
  finals: Sentence[];
  partial: TranscriptSegment;
  /** Expected row: 'same' continues the last committed turn, 'new' opens one. */
  expected: 'same' | 'new';
  /**
   * Set only where the vendor gives the live view strictly less information
   * than the final carries, so the two genuinely cannot be compared. Every
   * other scenario must assert it, or the guard stops guarding.
   */
  skipCommittedComparison?: true;
}

const LONG_COMPLETE_PARAGRAPH = `${'This is a long committed paragraph. '.repeat(11)}`.trim();

const SCENARIOS: Scenario[] = [
  {
    name: 'the same speaker continuing immediately stays in their row',
    finals: [
      sentence({
        id: 'turn-1',
        text: 'Committed words',
        speakerId: 'sp1',
        startMs: 1_000,
        endMs: 4_000,
        isComplete: false,
      }),
    ],
    partial: partialSegment({
      id: 'partial:m',
      text: 'and more words',
      speaker_id: 'sp1',
      start_ms: 4_100,
      end_ms: 5_000,
    }),
    expected: 'same',
  },
  {
    name: 'a different speaker starting right after gets their own row',
    finals: [
      sentence({
        id: 'turn-1',
        text: 'Committed words',
        speakerId: 'sp1',
        startMs: 1_000,
        endMs: 4_000,
        isComplete: false,
      }),
    ],
    partial: partialSegment({
      id: 'partial:m',
      text: 'no I disagree',
      speaker_id: 'sp2',
      start_ms: 4_050,
      end_ms: 5_000,
    }),
    expected: 'new',
  },
  {
    name: 'a different speaker overlapping the previous turn still gets their own row',
    finals: [
      sentence({
        id: 'turn-1',
        text: 'Committed words',
        speakerId: 'sp1',
        startMs: 1_000,
        endMs: 6_000,
        isComplete: false,
      }),
    ],
    partial: partialSegment({
      id: 'partial:m',
      text: 'actually wait',
      speaker_id: 'sp2',
      start_ms: 5_200,
      end_ms: 6_400,
    }),
    expected: 'new',
  },
  {
    // Reversed for LUM-0207. A pause no longer ends a turn: people stop for
    // longer than 1.5 s mid-thought constantly, and every one of those started
    // a row that repeated the speaker's name, so one monologue read as several
    // turns. A turn ends when somebody else starts talking.
    name: 'the same speaker returning after a real pause stays in their turn',
    finals: [
      sentence({
        id: 'turn-1',
        text: 'Committed words',
        speakerId: 'sp1',
        startMs: 1_000,
        endMs: 4_000,
        isComplete: true,
      }),
    ],
    partial: partialSegment({
      id: 'partial:m',
      text: 'one more thing',
      speaker_id: 'sp1',
      start_ms: 9_000,
      end_ms: 10_000,
    }),
    expected: 'same',
  },
  {
    // Reversed for LUM-0207: length no longer ends a turn. One person talking
    // is one turn however long, and splitting it was what produced "same
    // speaker continuous transcription showing in different lines or sections".
    name: 'a long finished paragraph stays one turn',
    finals: [
      sentence({
        id: 'turn-1',
        text: LONG_COMPLETE_PARAGRAPH,
        speakerId: 'sp1',
        startMs: 1_000,
        endMs: 40_000,
        isComplete: true,
      }),
    ],
    partial: partialSegment({
      id: 'partial:m',
      text: 'and then a new thought',
      speaker_id: 'sp1',
      start_ms: 40_200,
      end_ms: 41_000,
    }),
    expected: 'same',
  },
  {
    // The engine resolves no speaker for the first seconds of a new voice
    // (LUM-0192), so this is the most common live shape there is. Painting
    // those words inside the previous speaker's row and then dropping them to
    // their own row is the reflow the owner sees most often.
    // Reversed for LUM-0205, after four reports. An unattributed partial is not
    // evidence of a new speaker, only of attribution lagging the first seconds
    // of a turn; a row of its own is what produced the "Unknown speaker" line.
    name: 'an unattributed timed partial joins the active turn',
    finals: [
      sentence({
        id: 'turn-1',
        text: 'Committed words',
        speakerId: 'sp1',
        startMs: 1_000,
        endMs: 4_000,
        isComplete: false,
      }),
    ],
    partial: partialSegment({
      id: 'partial:m',
      text: 'still talking',
      start_ms: 4_100,
      end_ms: 5_000,
    }),
    expected: 'same',
  },
  {
    name: 'an unattributed partial continuing an unattributed turn stays in it',
    finals: [
      sentence({
        id: 'turn-1',
        text: 'Committed words',
        speakerId: null,
        startMs: 1_000,
        endMs: 4_000,
        isComplete: false,
      }),
    ],
    partial: partialSegment({
      id: 'partial:m',
      text: 'still talking',
      start_ms: 4_100,
      end_ms: 5_000,
    }),
    expected: 'same',
  },
  {
    name: 'an untimed hypothesis stays in the active turn',
    finals: [
      sentence({
        id: 'turn-1',
        text: 'The debate will take place',
        speakerId: 'sp1',
        startMs: 18_000,
        endMs: 37_000,
        isComplete: false,
      }),
    ],
    partial: partialSegment({
      id: 'partial:m',
      text: 'for 90 minutes',
      speaker_id: 'provisional-cluster',
      start_ms: 0,
      end_ms: 39_000,
    }),
    expected: 'same',
    // No position to place a row at, and Speechmatics folds these back into the
    // preceding speaker on finalization — so the committed comparison does not
    // apply and is deliberately not asserted.
    skipCommittedComparison: true,
  },
];

describe('live caption rows do not reflow (LUM-0191)', () => {
  for (const scenario of SCENARIOS) {
    it(`${scenario.name}, and the committed final agrees`, () => {
      const live = liveRowIndex(scenario.finals, scenario.partial);
      const expectedIndex =
        scenario.expected === 'same' ? scenario.finals.length - 1 : scenario.finals.length;
      expect(live).toBe(expectedIndex);

      if (!scenario.skipCommittedComparison) {
        expect(committedRowIndex(scenario.finals, scenario.partial)).toBe(expectedIndex);
      }
    });
  }

  it('never renders a different speaker inside the previous speaker row', () => {
    const finals = [
      sentence({
        id: 'turn-1',
        text: 'I think we should ship it',
        speakerId: 'sp1',
        startMs: 0,
        endMs: 5_000,
        isComplete: false,
      }),
    ];
    const tail = resolveLiveTurnViewState(
      finals,
      partialSegment({
        id: 'partial:m',
        text: 'hold on',
        speaker_id: 'sp2',
        start_ms: 4_900,
        end_ms: 5_600,
      })
    );

    expect(tail.kind).toBe('append');
    if (tail.kind !== 'append') return;
    expect(tail.hideTrailingFinal).toBeUndefined();
    expect(tail.sentence.speakerId).toBe('sp2');
    expect(tail.sentence.text).toBe('hold on');
    expect(tail.sentence.text).not.toContain('ship it');
  });

  it('does not paint a re-emitted finalized hypothesis a second time', () => {
    // Speechmatics repeats a previous speaker's finalized hypothesis, with its
    // original timing, after the next speaker's final has landed.
    const finals = [
      sentence({
        id: 'turn-a',
        text: 'First speaker talking',
        speakerId: 'spA',
        startMs: 0,
        endMs: 6_000,
        isComplete: false,
      }),
      sentence({
        id: 'turn-b',
        text: 'Second speaker replies.',
        speakerId: 'spB',
        startMs: 6_100,
        endMs: 12_000,
        isComplete: true,
      }),
    ];
    const tail = resolveLiveTurnViewState(
      finals,
      partialSegment({
        id: 'partial:m',
        text: 'First speaker talking',
        speaker_id: 'spA',
        start_ms: 9_000,
        end_ms: 10_000,
      })
    );

    expect(tail.kind).toBe('none');
  });

  it('still gives a real interruption its own row', () => {
    // Same overlap shape, but the row above is mid-utterance — someone talking
    // over it is new speech, not a re-emission.
    const finals = [
      sentence({
        id: 'turn-a',
        text: 'First speaker talking',
        speakerId: 'spA',
        startMs: 0,
        endMs: 6_000,
        isComplete: false,
      }),
    ];
    const tail = resolveLiveTurnViewState(
      finals,
      partialSegment({
        id: 'partial:m',
        text: 'sorry, one second',
        speaker_id: 'spB',
        start_ms: 5_400,
        end_ms: 6_400,
      })
    );

    expect(tail.kind).toBe('append');
    if (tail.kind !== 'append') return;
    expect(tail.hideTrailingFinal).toBeUndefined();
    expect(tail.sentence.speakerId).toBe('spB');
  });

  it('keeps one row identity across a speaker revision inside one turn', () => {
    const finals = [
      sentence({
        id: 'turn-1',
        text: 'Committed words',
        speakerId: 'sp1',
        startMs: 0,
        endMs: 4_000,
        isComplete: false,
      }),
    ];
    // The vendor revises its provisional speaker mid-utterance and then settles
    // back. The row must not remount underneath the user while that happens.
    const revisions: Array<string | null> = ['sp1', 'sp1', 'sp1'];
    const ids = ['and', 'and more', 'and more words'].map((text, index) => {
      const tail = resolveLiveTurnViewState(
        finals,
        partialSegment({
          id: 'partial:m',
          text,
          speaker_id: revisions[index] ?? null,
          start_ms: 4_100,
          end_ms: 4_100 + text.length * 100,
        })
      );
      return tail.kind === 'append' ? tail.sentence.id : 'none';
    });

    expect(new Set(ids).size).toBe(1);
    expect(ids[0]).toBe('turn-1');
  });
});
