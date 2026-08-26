import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { EMPTY_GROUPING_CACHE, regroupIncrementally } from './incrementalGrouping.js';
import { groupIntoSentences, markSpeakerContinuations } from './transcript.js';
import { normalizeSegment, segmentsEqual, shouldClearPartialForFinal } from './transcriptCursor.js';
import { resolveLiveTurnViewState, tailPrefixCount } from './transcriptTailView.js';

const TURN_A = 'turn-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';
const TURN_B = 'turn-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb';
const TURN_C = 'turn-cccccccccccccccccccccccccccccccc';
const TURN_D = 'turn-dddddddddddddddddddddddddddddddd';
const TURN_E = 'turn-eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee';

function segment(
  id: string,
  text: string,
  turnKey: string | null,
  speakerId: string | null,
  startMs: number,
  endMs: number
): TranscriptSegment {
  return {
    id,
    meeting_id: 'meeting',
    start_ms: startMs,
    end_ms: endMs,
    text,
    language: null,
    speaker_id: speakerId,
    turn_key: turnKey,
  };
}

describe('backend turn membership', () => {
  it('keeps partial, final, and late owner repairs on one stable row key', () => {
    const openingPartial = segment('partial', 'Hello', TURN_A, null, 0, 400);
    const openingTail = resolveLiveTurnViewState([], openingPartial);
    expect(openingTail.kind).toBe('append');
    if (openingTail.kind !== 'append') throw new Error('expected opening tail');
    expect(openingTail.sentence.id).toBe(TURN_A);

    const firstFinal = segment('final-a1', 'Hello', TURN_A, null, 0, 400);
    const firstRows = groupIntoSentences([firstFinal]);
    const growingPartial = segment('partial', 'Hello there', TURN_A, null, 0, 800);
    const growingTail = resolveLiveTurnViewState(firstRows, growingPartial);
    expect(growingTail.kind).toBe('append');
    if (growingTail.kind !== 'append') throw new Error('expected growing tail');
    expect(growingTail.sentence).toMatchObject({
      id: TURN_A,
      turnKey: TURN_A,
      text: 'Hello there',
    });
    expect(tailPrefixCount(firstRows, growingTail)).toBe(0);

    const committed = [firstFinal, segment('final-a2', 'there', TURN_A, null, 400, 800)];
    const committedRows = groupIntoSentences(committed);
    expect(committedRows).toHaveLength(1);
    expect(committedRows[0]).toMatchObject({ id: TURN_A, text: 'Hello there' });

    const nextPartial = segment('partial', 'Sorry', TURN_B, 'speaker-b', 810, 1_100);
    const nextTail = resolveLiveTurnViewState(committedRows, nextPartial);
    expect(nextTail.kind).toBe('append');
    if (nextTail.kind !== 'append') throw new Error('expected next-speaker tail');
    expect(nextTail.sentence).toMatchObject({ id: TURN_B, speakerId: 'speaker-b' });
    expect(tailPrefixCount(committedRows, nextTail)).toBe(1);

    const ownerA = committed.map((row) => ({
      ...row,
      speaker_id: 'speaker-a',
      speaker_updated_at: 10,
    }));
    const ownerB = ownerA.map((row) => ({
      ...row,
      speaker_id: 'speaker-b',
      speaker_updated_at: 20,
    }));
    expect(groupIntoSentences(ownerA)[0]).toMatchObject({
      id: TURN_A,
      speakerId: 'speaker-a',
      text: 'Hello there',
    });
    expect(groupIntoSentences(ownerB)[0]).toMatchObject({
      id: TURN_A,
      speakerId: 'speaker-b',
      text: 'Hello there',
    });
  });

  it('never removes settled characters while keyed owners heal and turns append', () => {
    const a1 = segment('a1', 'A steady', TURN_A, null, 0, 500);
    const a2 = segment('a2', 'opening', TURN_A, null, 500, 900);
    const b = segment('b', 'brief answer', TURN_B, 'speaker-b', 900, 1_800);
    const frames: TranscriptSegment[][] = [
      [a1],
      [a1, a2],
      [
        { ...a1, speaker_id: 'speaker-a', speaker_updated_at: 10 },
        { ...a2, speaker_id: 'speaker-a', speaker_updated_at: 10 },
      ],
      [
        { ...a1, speaker_id: 'speaker-c', speaker_updated_at: 20 },
        { ...a2, speaker_id: 'speaker-c', speaker_updated_at: 20 },
        b,
      ],
    ];

    let cache = EMPTY_GROUPING_CACHE;
    let settled = new Map<string, string>();
    for (const frame of frames) {
      cache = regroupIncrementally(cache, frame);
      const next = new Map(cache.sentences.map((row) => [row.id, row.text]));
      for (const [id, text] of settled) {
        expect(next.get(id)?.startsWith(text), `${id} lost settled text`).toBe(true);
      }
      settled = next;
    }
    expect(cache.sentences.map((row) => [row.id, row.text])).toEqual([
      [TURN_A, 'A steady opening'],
      [TURN_B, 'brief answer'],
    ]);
  });

  it('keeps a brief third-speaker interruption separate between the same neighbour', () => {
    const rows = groupIntoSentences([
      segment('a1', 'We were talking.', TURN_A, 'speaker-a', 0, 3_000),
      segment('c', 'One second.', TURN_C, 'speaker-c', 3_000, 4_000),
      segment('a2', 'Then we continued.', TURN_E, 'speaker-a', 4_000, 7_000),
    ]);
    expect(rows.map((row) => [row.id, row.speakerId, row.text])).toEqual([
      [TURN_A, 'speaker-a', 'We were talking.'],
      [TURN_C, 'speaker-c', 'One second.'],
      [TURN_E, 'speaker-a', 'Then we continued.'],
    ]);
  });

  it('marks same-speaker backend turns as continuation chrome without merging them', () => {
    const rows = markSpeakerContinuations(
      groupIntoSentences([
        segment('a1', 'First thought.', TURN_A, 'speaker-a', 0, 1_000),
        segment('a2', 'Second thought.', TURN_E, 'speaker-a', 1_000, 2_000),
      ])
    );
    expect(rows).toHaveLength(2);
    expect(rows.map((row) => !!row.continuesSpeaker)).toEqual([false, true]);
  });

  it('retains the neighbour-based resolver only for wholly keyless legacy documents', () => {
    const rows = groupIntoSentences([
      segment('legacy-a', 'Alpha.', null, 'speaker-a', 0, 1_000),
      segment('legacy-hole', 'three opening words', null, null, 1_000, 1_600),
      segment('legacy-b', 'Beta.', null, 'speaker-b', 1_600, 2_500),
    ]);
    expect(rows.map((row) => [row.speakerId, row.text])).toEqual([
      ['speaker-a', 'Alpha.'],
      ['speaker-b', 'three opening words Beta.'],
    ]);
  });

  it('renders a keyless ambiguous partial beside keyed finals as a neutral separate tail', () => {
    const finals = groupIntoSentences([
      segment('a', 'Current speaker.', TURN_A, 'speaker-a', 0, 1_000),
    ]);
    const partial = segment('partial', 'brief interruption', null, null, 800, 1_400);
    const tail = resolveLiveTurnViewState(finals, partial);
    expect(tail.kind).toBe('append');
    if (tail.kind !== 'append') throw new Error('expected neutral partial tail');
    expect(tail.sentence).toMatchObject({
      id: 'partial',
      turnKey: null,
      speakerId: null,
      text: 'brief interruption',
    });
    expect(tailPrefixCount(finals, tail)).toBe(1);
  });

  it('keeps an overlapping distinct-key interruption visible and committed in place', () => {
    const prior = segment('final-a', 'Finished sentence.', TURN_A, 'speaker-a', 0, 2_000);
    const interruption = segment('partial', 'Wait a moment.', TURN_C, 'speaker-c', 1_400, 2_600);
    const finals = groupIntoSentences([prior]);
    expect(finals[0]?.isComplete).toBe(true);

    const live = resolveLiveTurnViewState(finals, interruption);
    expect(live.kind).toBe('append');
    if (live.kind !== 'append') throw new Error('expected keyed interruption');
    expect(tailPrefixCount(finals, live)).toBe(1);
    expect(live.sentence).toMatchObject({
      id: TURN_C,
      turnKey: TURN_C,
      speakerId: 'speaker-c',
      text: 'Wait a moment.',
    });

    const committed = groupIntoSentences([{ ...prior }, { ...interruption, id: 'final-c' }]);
    expect(committed.map((row) => [row.id, row.text])).toEqual([
      [TURN_A, 'Finished sentence.'],
      [TURN_C, 'Wait a moment.'],
    ]);
  });

  it('normalizes membership, compares it, and clears only the matching keyed partial', () => {
    const { turn_key: _legacyTurnKey, ...camelInput } = segment('p', 'text', null, null, 0, 1);
    const camel = normalizeSegment({ ...camelInput, turnKey: TURN_A });
    expect(camel.turn_key).toBe(TURN_A);
    const { turnKey: _camelAlias, ...same } = camel;
    expect(segmentsEqual(camel, same)).toBe(true);
    expect(segmentsEqual(camel, { ...same, turn_key: TURN_B })).toBe(false);

    expect(shouldClearPartialForFinal(camel, { ...same, id: 'final-a' })).toBe(true);
    expect(shouldClearPartialForFinal(camel, { ...same, id: 'final-b', turn_key: TURN_B })).toBe(
      false
    );
    const { turn_key: _snakeKey, ...keylessFinal } = same;
    expect(shouldClearPartialForFinal(camel, { ...keylessFinal, id: 'keyless-final' })).toBe(false);
    expect(
      shouldClearPartialForFinal(
        { ...camel, turn_key: null, turnKey: null },
        { ...same, id: 'ambiguous-final', turn_key: TURN_B }
      )
    ).toBe(true);
  });

  it('fails malformed and conflicting aliases closed before they can control row identity', () => {
    const base = segment('hostile', 'text', null, 'speaker-a', 0, 1_000);
    const hostileKeys = [
      '__proto__',
      `turn-${'a'.repeat(33)}`,
      ` ${TURN_A}`,
      `${TURN_A} `,
      TURN_A.toUpperCase(),
      'turn-0123456789abcdef0123456789abcdeg',
    ];
    for (const turn_key of hostileKeys) {
      const normalized = normalizeSegment({ ...base, turn_key });
      expect(normalized.turn_key, turn_key).toBeNull();
      expect(normalized.turnKey, turn_key).toBeNull();
      const grouped = groupIntoSentences([{ ...base, turn_key }]);
      expect(grouped[0]).toMatchObject({ id: 'hostile', turnKey: null });
      const live = resolveLiveTurnViewState([], { ...base, turn_key });
      expect(live.kind).toBe('append');
      if (live.kind !== 'append') throw new Error('expected keyless hostile tail');
      expect(live.sentence).toMatchObject({ id: 'hostile', turnKey: null });
    }

    for (const [turn_key, turnKey] of [
      [TURN_A, TURN_B],
      [TURN_B, TURN_A],
    ] as const) {
      const conflicted = { ...base, turn_key, turnKey };
      const normalized = normalizeSegment(conflicted);
      expect(normalized).toMatchObject({ turn_key: null, turnKey: null });
      expect(groupIntoSentences([conflicted])[0]).toMatchObject({
        id: 'hostile',
        turnKey: null,
      });
    }

    expect(normalizeSegment({ ...base, turn_key: TURN_D, turnKey: TURN_D })).toMatchObject({
      turn_key: TURN_D,
      turnKey: TURN_D,
    });
  });
});
