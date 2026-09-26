import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { EMPTY_GROUPING_CACHE, regroupIncrementally } from './incrementalGrouping.js';
import { groupIntoSentences } from './transcript.js';

const key = (n: number) => `turn-${n.toString(16).padStart(32, '0')}`;
const source = (n: number) => `00000000-0000-4000-8000-${n.toString(16).padStart(12, '0')}`;
function segment(n: number, text: string, start: number, end: number, turn = 1): TranscriptSegment {
  return {
    id: source(n),
    meeting_id: 'synthetic-legacy',
    language: 'en',
    text,
    start_ms: start,
    end_ms: end,
    turn_key: key(turn),
    speaker_id: 'A',
  };
}
function fixtureRow(rows: TranscriptSegment[], index: number): TranscriptSegment {
  const row = rows[index];
  if (!row) throw new Error(`Missing synthetic source ${index}`);
  return row;
}
function repair(row: TranscriptSegment, turn: number, owner: string | null): TranscriptSegment {
  return {
    ...row,
    turn_key: key(turn),
    speaker_id: owner,
    speaker_updated_at: 20,
    speaker_update_reason: 'late_acoustic_boundary',
  };
}
const shape = (rows: ReturnType<typeof groupIntoSentences>) => rows.map((r) => [r.id, r.text]);

describe('legacy live boundary presentation', () => {
  it('keeps displayed membership while exposing each newly corrected source owner', () => {
    const before = [
      segment(1, 'First.', 0, 1000),
      segment(2, 'Second.', 1000, 2000),
      segment(3, 'Later.', 2000, 3000, 3),
    ];
    const cache = regroupIncrementally(EMPTY_GROUPING_CACHE, before);
    const next = [
      fixtureRow(before, 0),
      repair(fixtureRow(before, 1), 2, 'B'),
      fixtureRow(before, 2),
    ];
    const result = regroupIncrementally(cache, next);
    expect(shape(result.sentences)).toEqual(shape(cache.sentences));
    expect(result.sentences[0]?.speakerId).toBeNull();
    expect(
      result.sentences[0]?.ownershipSpans?.map((s) => [
        s.text,
        s.speakerId,
        s.turnKey,
        s.segmentIds,
      ])
    ).toEqual([
      ['First.', 'A', key(1), [source(1)]],
      [' Second.', 'B', key(2), [source(2)]],
    ]);
    expect(result.sentences[1]).toBe(cache.sentences[1]);
    expect(result.segments).toBe(next);
    expect(next.every((row) => row.presentation == null)).toBe(true);
  });

  it('reconstructs a mid-word UTF-8 split without adding a space or changing owners', () => {
    const before = [segment(1, 'A café nearby.', 0, 3000)];
    const cache = regroupIncrementally(EMPTY_GROUPING_CACHE, before);
    const next = [
      repair({ ...fixtureRow(before, 0), text: 'A ca', end_ms: 1000 }, 1, 'A'),
      repair(segment(2, 'fé nearby.', 1000, 3000), 2, 'B'),
    ];
    const result = regroupIncrementally(cache, next);
    expect(shape(result.sentences)).toEqual(shape(cache.sentences));
    expect(result.sentences[0]?.ownershipSpans?.map((s) => [s.text, s.speakerId])).toEqual([
      ['A ca', 'A'],
      ['fé nearby.', 'B'],
    ]);
    expect(result.sentences[0]?.ownershipSpans?.flatMap((s) => s.segmentIds)).toEqual(
      next.map((r) => r.id)
    );
  });

  it('preserves a proven split through later frames and appends a separate source receipt', () => {
    const original = segment(1, 'Before after.', 0, 2000);
    const first = regroupIncrementally(EMPTY_GROUPING_CACHE, [original]);
    const split = [
      repair({ ...original, text: 'Before ', end_ms: 1000 }, 1, 'A'),
      repair(segment(2, 'after.', 1000, 2000), 2, 'B'),
    ];
    const corrected = regroupIncrementally(first, split);
    const appended = [...split, { ...segment(3, 'More.', 2000, 3000, 2), speaker_id: 'B' }];
    const next = regroupIncrementally(corrected, appended);
    expect(next.sentences.map((r) => r.text)).toEqual(['Before after. More.']);
    expect(next.sentences[0]?.id).toBe(key(1));
    expect(next.sentences[0]?.ownershipSpans?.flatMap((s) => s.segmentIds)).toEqual(
      appended.map((r) => r.id)
    );
    const relabelled = appended.map((r) =>
      r.id === source(2)
        ? { ...r, speaker_id: null, speaker_update_reason: 'late_acoustic_boundary_unknown' }
        : r
    );
    const latest = regroupIncrementally(next, relabelled);
    expect(latest.sentences.map((r) => r.text)).toEqual(['Before after. More.']);
    expect(latest.sentences[0]?.ownershipSpans?.map((s) => [s.text, s.speakerId])).toEqual([
      ['Before ', 'A'],
      ['after.', null],
      [' More.', 'B'],
    ]);
  });

  it.each(['text', 'gap', 'existing-source', 'wrong-meeting'] as const)(
    'refuses an unproven split: %s',
    (kind) => {
      const original = segment(1, 'Before after.', 0, 2000);
      const existing = segment(9, 'Elsewhere.', 3000, 4000, 9);
      const first = regroupIncrementally(EMPTY_GROUPING_CACHE, [original, existing]);
      let child = repair(segment(2, 'after.', 1000, 2000), 2, 'B');
      if (kind === 'text') child = { ...child, text: 'different.' };
      if (kind === 'gap') child = { ...child, start_ms: 1001 };
      if (kind === 'existing-source') child = { ...child, id: existing.id };
      if (kind === 'wrong-meeting') child = { ...child, meeting_id: 'another' };
      const next = [
        repair({ ...original, text: 'Before ', end_ms: 1000 }, 1, 'A'),
        child,
        ...(kind === 'existing-source' ? [] : [existing]),
      ];
      const result = regroupIncrementally(first, next);
      expect(result.sentences).toEqual(groupIntoSentences(next));
      expect(result.sentences.every((r) => r.ownershipSpans === undefined)).toBe(true);
    }
  );

  it('does not retain retracted source text after a proven repair', () => {
    const original = [segment(1, 'Keep.', 0, 1000), segment(2, 'Retract.', 1000, 2000)];
    const before = regroupIncrementally(EMPTY_GROUPING_CACHE, original);
    const corrected = [fixtureRow(original, 0), repair(fixtureRow(original, 1), 2, 'B')];
    const live = regroupIncrementally(before, corrected);
    expect(live.sentences[0]?.text).toBe('Keep. Retract.');
    const remaining = [fixtureRow(corrected, 0)];
    const result = regroupIncrementally(live, remaining);
    expect(result.sentences).toEqual(groupIntoSentences(remaining));
    expect(result.sentences.map((r) => r.text)).toEqual(['Keep.']);
  });

  it('invalidates the view receipt when a source is edited rather than partitioned', () => {
    const original = [segment(1, 'First.', 0, 1000), segment(2, 'Old.', 1000, 2000)];
    const before = regroupIncrementally(EMPTY_GROUPING_CACHE, original);
    const corrected = [fixtureRow(original, 0), repair(fixtureRow(original, 1), 2, 'B')];
    const live = regroupIncrementally(before, corrected);
    const edited = [
      fixtureRow(corrected, 0),
      { ...fixtureRow(corrected, 1), text: 'Edited.', speaker_update_reason: 'manual_text_edit' },
    ];
    expect(regroupIncrementally(live, edited).sentences).toEqual(groupIntoSentences(edited));
  });

  it('a fresh cache uses only retained native membership, with no invented history', () => {
    const original = [segment(1, 'First.', 0, 1000), segment(2, 'Second.', 1000, 2000)];
    const before = regroupIncrementally(EMPTY_GROUPING_CACHE, original);
    const corrected = [fixtureRow(original, 0), repair(fixtureRow(original, 1), 2, 'B')];
    expect(regroupIncrementally(before, corrected).sentences).toHaveLength(1);
    const reloaded = regroupIncrementally(EMPTY_GROUPING_CACHE, corrected);
    expect(reloaded.sentences).toEqual(groupIntoSentences(corrected));
    expect(reloaded.sentences).toHaveLength(2);
    expect(reloaded.sentences.map((r) => r.speakerId)).toEqual(['A', 'B']);
  });
  it('a source withdrawal keeps its text visible but grants no neighboring identity', () => {
    const original = [segment(1, 'First.', 0, 1000), segment(2, 'Second.', 1000, 2000)];
    const before = regroupIncrementally(EMPTY_GROUPING_CACHE, original);
    const corrected = [fixtureRow(original, 0), repair(fixtureRow(original, 1), 2, 'B')];
    const live = regroupIncrementally(before, corrected);
    const withdrawn = [
      fixtureRow(corrected, 0),
      {
        ...fixtureRow(corrected, 1),
        speaker_id: null,
        speaker_update_reason: 'acoustic_source_uncertain',
      },
    ];
    const result = regroupIncrementally(live, withdrawn);
    expect(shape(result.sentences)).toEqual(shape(live.sentences));
    expect(result.sentences[0]?.ownershipSpans?.map((s) => [s.text, s.speakerId])).toEqual([
      ['First.', 'A'],
      [' Second.', null],
    ]);
    expect(result.sentences[0]?.speakerId).toBeNull();
  });

  it('does not turn an unrelated insertion into the tail of a previously drawn source', () => {
    const original = [segment(1, 'First.', 0, 1000), segment(2, 'Last.', 2000, 3000)];
    const before = regroupIncrementally(EMPTY_GROUPING_CACHE, original);
    const corrected = [fixtureRow(original, 0), repair(fixtureRow(original, 1), 2, 'B')];
    const live = regroupIncrementally(before, corrected);
    const inserted = [
      fixtureRow(corrected, 0),
      segment(3, 'Inserted.', 1000, 2000),
      fixtureRow(corrected, 1),
    ];
    const result = regroupIncrementally(live, inserted);
    expect(result.sentences).toEqual(groupIntoSentences(inserted));
    expect(result.sentences.map((r) => r.text)).toEqual(['First. Inserted.', 'Last.']);
  });
});
