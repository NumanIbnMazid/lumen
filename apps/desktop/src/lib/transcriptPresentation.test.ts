import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { EMPTY_GROUPING_CACHE, regroupIncrementally } from './incrementalGrouping.js';
import { capturedRowToTranscriptSegment } from './meetingEvidenceCapture.testSupport.js';
import { groupIntoSentences } from './transcript.js';
import { mergeTranscriptDelta, normalizeSegment, segmentsEqual } from './transcriptCursor.js';
import { reflowParagraphDisplayLines } from './transcriptParagraphReflow.js';
import { projectTranscriptParagraphs } from './transcriptParagraphs.js';
import { normalizePresentation } from './transcriptPresentation.js';
import { resolveTailViewState } from './transcriptTailView.js';

const turn = `turn-${'a'.repeat(32)}`;
const repairedTurn = `turn-${'b'.repeat(32)}`;
const source = '00000000-0000-0000-0000-000000000001';
const bytes = (text: string) => new TextEncoder().encode(text).length;
function row(
  id: string,
  text: string,
  start: number,
  end: number,
  owner: string | null,
  offset = 0,
  total = bytes(text),
  sourceId = source,
  order = 1
): TranscriptSegment {
  return {
    id: offset === 0 ? sourceId : id,
    text,
    meeting_id: 'synthetic',
    start_ms: start,
    end_ms: end,
    language: 'en',
    speaker_id: owner,
    created_at: order,
    turn_key: turn,
    presentation: {
      turn_key: turn,
      source_id: sourceId,
      source_order: order,
      source_bytes: total,
      byte_start: offset,
      byte_end: offset + bytes(text),
    },
  };
}
const split = () => [
  row('first', '你好', 0, 200, 'A', 0, 16),
  { ...row('middle', "can't", 200, 400, null, 6, 16), turn_key: repairedTurn },
  row('last', ' wait', 400, 600, 'B', 11, 16),
];

describe('persisted caption presentation', () => {
  it.each([
    { start: 1000, expectedCount: 1 },
    { start: 2000, expectedCount: 2 },
    { start: 500, expectedCount: 2 },
  ])('aggregates only touching ownership intervals ($start)', ({ start, expectedCount }) => {
    const result = groupIntoSentences([
      row('first', 'Alpha', 0, 1000, 'A', 0, 11),
      row('second', ' beta.', start, 3000, 'A', 5, 11),
    ]);
    expect(result[0]?.text).toBe('Alpha beta.');
    expect(result[0]?.ownershipSpans).toHaveLength(expectedCount);
    expect(result[0]?.ownershipSpans?.[0]?.endMs).toBe(expectedCount === 1 ? 3000 : 1000);
    expect(result[0]?.ownershipSpans?.map((span) => span.text).join('')).toBe('Alpha beta.');
  });

  it('keeps exact Unicode text and display identity while acoustic children change', () => {
    const original = groupIntoSentences([row('first', "你好can't wait", 0, 600, 'A')]);
    const repaired = groupIntoSentences(split());
    expect(repaired).toHaveLength(1);
    expect(repaired[0]?.id).toBe(original[0]?.id);
    expect(repaired[0]?.text).toBe(original[0]?.text);
    expect(repaired[0]?.speakerId).toBeNull();
    expect(repaired[0]?.ownershipSpans?.map((span) => span.speakerId)).toEqual(['A', null, 'B']);
    expect(repaired[0]?.ownershipSpans?.map((span) => span.text).join('')).toBe(original[0]?.text);
  });

  it('keeps independent source order after late descendant insertion and reload', () => {
    const next = row(
      'next',
      'New sentence.',
      700,
      900,
      'B',
      0,
      13,
      '00000000-0000-0000-0000-000000000002',
      2
    );
    const originals = [row('first', "你好can't wait", 0, 600, 'A'), next];
    const firstCache = regroupIncrementally(EMPTY_GROUPING_CACHE, originals);
    const changed = mergeTranscriptDelta(
      originals,
      split().map((segment) => ({ ...segment, speaker_updated_at: 10 }))
    );
    const incremental = regroupIncrementally(firstCache, changed);
    const reloaded = groupIntoSentences(JSON.parse(JSON.stringify(changed)) as TranscriptSegment[]);
    expect(incremental.sentences).toEqual(reloaded);
    expect(reloaded[0]?.text).toBe("你好can't wait New sentence.");
    expect(mergeTranscriptDelta(changed, changed)).toBe(changed);
  });

  it('keeps a genuine new presentation turn separate', () => {
    const next = row(
      'next',
      'Next.',
      700,
      900,
      'A',
      0,
      5,
      '00000000-0000-0000-0000-000000000002',
      2
    );
    if (!next.presentation) throw new Error('fixture lineage missing');
    next.presentation = { ...next.presentation, turn_key: repairedTurn };
    const result = groupIntoSentences([...split(), next]);
    expect(result.map((sentence) => sentence.id)).toEqual([turn, repairedTurn]);
  });

  it.each(['gap', 'overlap', 'conflicting_order', 'missing_tail', 'duplicate'])(
    'refuses %s lineage without dropping or guessing text',
    (kind) => {
      const rows = split();
      const middle = rows[1]?.presentation;
      if (!middle || !rows[0]) throw new Error('fixture missing');
      if (kind === 'gap') middle.byte_start = 7;
      if (kind === 'overlap') middle.byte_start = 5;
      if (kind === 'conflicting_order') middle.source_order = 8;
      if (kind === 'missing_tail') rows.pop();
      if (kind === 'duplicate') rows.push({ ...rows[0], id: 'duplicate' });
      const result = groupIntoSentences(rows);
      expect(result.every((sentence) => sentence.ownershipSpans === undefined)).toBe(true);
      const expected = rows
        .map((r) => r.text.trim())
        .join(' ')
        .replace(/\s+/g, ' ');
      expect(
        result
          .map((r) => r.text)
          .join(' ')
          .replace(/\s+/g, ' ')
      ).toBe(expected);
    }
  );

  it('never merges two ownership containers into one paragraph or splits their bytes', () => {
    const before = projectTranscriptParagraphs(
      groupIntoSentences([row('first', "你好can't wait", 0, 600, 'A')])
    );
    const after = projectTranscriptParagraphs(groupIntoSentences(split()));
    expect(after[0]?.key).toBe(before[0]?.key);
    const lines = reflowParagraphDisplayLines(after[0]?.lines ?? []);
    expect(lines).toHaveLength(1);
    expect(lines[0]?.text).toBe("你好can't wait");
  });

  it('does not let a mutable partial replace committed ownership markup', () => {
    const finals = groupIntoSentences(split());
    const tail = resolveTailViewState(finals, {
      ...row('partial', "你好can't wait for me", 0, 900, 'B'),
      presentation: null,
    });
    expect(tail.kind).toBe('append');
    if (tail.kind !== 'append') throw new Error('tail');
    expect(tail.hideTrailingFinal).not.toBe(true);
    expect(tail.sentence.id).not.toBe(finals[0]?.id);
    expect(tail.sentence.text).toBe('for me');
    expect(tail.sentence.ownershipSpans).toBeUndefined();
  });

  it('keeps historical objects and spans when a new final appends to a long recording', () => {
    const rows = Array.from({ length: 2000 }, (_, i) => {
      const sourceId = `00000000-0000-0000-0000-${(i + 1).toString(16).padStart(12, '0')}`;
      const value = row(`row-${i}`, 'Word.', i * 1000, i * 1000 + 500, 'A', 0, 5, sourceId, i + 1);
      if (!value.presentation) throw new Error('fixture');
      value.presentation.turn_key = `turn-${(i + 1).toString(16).padStart(32, '0')}`;
      return value;
    });
    const cache = regroupIncrementally(EMPTY_GROUPING_CACHE, rows);
    const addition = row(
      'last',
      'Another.',
      2000000,
      2000500,
      'B',
      0,
      8,
      '00000000-0000-0000-0000-00000000ffff',
      2001
    );
    const next = regroupIncrementally(cache, [...rows, addition]);
    expect(next.sentences[0]).toBe(cache.sentences[0]);
    expect(next.sentences[1999]).toBe(cache.sentences[1999]);
    expect(next.sentences[0]?.ownershipSpans).toBe(cache.sentences[0]?.ownershipSpans);
    expect(next.sentences).toEqual(groupIntoSentences([...rows, addition]));
  });

  it('rejects reused source order across turns and a replaced original source id', () => {
    const a = row('a', 'First.', 0, 100, 'A');
    const b = row('b', 'Second.', 200, 300, 'B', 0, 7, '00000000-0000-0000-0000-000000000002', 1);
    if (!b.presentation) throw new Error('fixture');
    b.presentation.turn_key = repairedTurn;
    expect(groupIntoSentences([a, b]).every((s) => s.ownershipSpans === undefined)).toBe(true);
    expect(
      groupIntoSentences([{ ...a, id: 'replaced-original' }])[0]?.ownershipSpans
    ).toBeUndefined();
    expect(normalizePresentation({ ...a.presentation, unexpected: true }, a.text)).toBeNull();
  });

  it('normalizes bounded metadata and detects metadata-only delta updates', () => {
    const a = row('a', 'Hello.', 0, 500, 'A');
    if (!a.presentation) throw new Error('fixture missing');
    const b = { ...a, presentation: { ...a.presentation, turn_key: repairedTurn } };
    expect(segmentsEqual(a, b)).toBe(false);
    expect(normalizePresentation({ ...a.presentation, source_bytes: 100_000 }, a.text)).toBeNull();
    expect(
      normalizePresentation(
        { ...a.presentation, source_order: Number.MAX_SAFE_INTEGER + 1 },
        a.text
      )
    ).toBeNull();
    expect(normalizeSegment(a).presentation).toEqual(a.presentation);
    expect(
      capturedRowToTranscriptSegment({
        ...a,
        speaker_id: a.speaker_id ?? null,
        speaker_updated_at: null,
        speaker_update_reason: null,
      }).presentation
    ).toEqual(a.presentation);
  });
});
