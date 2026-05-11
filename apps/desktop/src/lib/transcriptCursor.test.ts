import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import {
  applyPartialUpdate,
  highestCursorMs,
  inheritSpeakerForPartial,
  mergeTranscriptDelta,
  normalizeSegment,
  rowCursorMs,
  segmentsEqual,
} from './transcriptCursor.js';

function mkRow(
  id: string,
  startMs: number,
  opts: {
    endMs?: number;
    text?: string;
    speakerId?: string | null;
    speakerUpdatedAt?: number | null;
    createdAt?: number;
    language?: string | null;
  } = {}
): TranscriptSegment {
  return {
    id,
    meeting_id: 'm1',
    start_ms: startMs,
    end_ms: opts.endMs ?? startMs + 1000,
    text: opts.text ?? id,
    language: opts.language ?? 'en',
    speaker_id: opts.speakerId ?? null,
    speaker_updated_at: opts.speakerUpdatedAt ?? null,
    speaker_update_reason: null,
    created_at: opts.createdAt ?? 0,
  };
}

describe('normalizeSegment', () => {
  it('prefers snake_case when both shapes are present', () => {
    const out = normalizeSegment({
      id: 'a',
      meeting_id: 'm1',
      meetingId: 'm1',
      start_ms: 1000,
      startMs: 1000,
      end_ms: 2000,
      endMs: 2000,
      text: 'hi',
      language: 'en',
    });
    expect(out.meeting_id).toBe('m1');
    expect(out.start_ms).toBe(1000);
    expect(out.end_ms).toBe(2000);
  });

  it('falls back to camelCase when snake_case is missing/zero', () => {
    const out = normalizeSegment({
      id: 'a',
      meeting_id: '',
      meetingId: 'm1',
      start_ms: 0,
      startMs: 500,
      end_ms: 0,
      endMs: 1500,
      text: 'hi',
      language: null,
    });
    expect(out.meeting_id).toBe('m1');
    expect(out.start_ms).toBe(500);
    expect(out.end_ms).toBe(1500);
  });

  it('normalises speaker fields to null when absent', () => {
    const out = normalizeSegment({
      id: 'a',
      meeting_id: 'm1',
      start_ms: 0,
      end_ms: 1000,
      text: 'hi',
      language: 'en',
    });
    expect(out.speaker_id).toBeNull();
    expect(out.speaker_updated_at).toBeNull();
    expect(out.speaker_update_reason).toBeNull();
  });
});

describe('rowCursorMs / highestCursorMs', () => {
  it('returns 0 when neither created_at nor speaker_updated_at is set', () => {
    expect(rowCursorMs(mkRow('a', 0))).toBe(0);
  });

  it('returns the max of created_at and speaker_updated_at', () => {
    expect(rowCursorMs(mkRow('a', 0, { createdAt: 100, speakerUpdatedAt: 200 }))).toBe(200);
    expect(rowCursorMs(mkRow('a', 0, { createdAt: 300, speakerUpdatedAt: 50 }))).toBe(300);
  });

  it('ignores NaN / negative values', () => {
    expect(rowCursorMs(mkRow('a', 0, { createdAt: Number.NaN, speakerUpdatedAt: -1 }))).toBe(0);
  });

  it('highestCursorMs returns 0 for empty input', () => {
    expect(highestCursorMs([])).toBe(0);
  });

  it('highestCursorMs picks the row-level max across the batch', () => {
    const rows = [
      mkRow('a', 0, { createdAt: 10 }),
      mkRow('b', 0, { createdAt: 50, speakerUpdatedAt: 100 }),
      mkRow('c', 0, { createdAt: 70 }),
    ];
    expect(highestCursorMs(rows)).toBe(100);
  });
});

describe('mergeTranscriptDelta', () => {
  it('returns the same reference when delta is empty', () => {
    const prev = [mkRow('a', 0), mkRow('b', 1000)];
    expect(mergeTranscriptDelta(prev, [])).toBe(prev);
  });

  it('appends genuinely new rows in order', () => {
    const prev = [mkRow('a', 0)];
    const next = mergeTranscriptDelta(prev, [mkRow('b', 1000), mkRow('c', 2000)]);
    expect(next).not.toBe(prev);
    expect(next.map((r) => r.id)).toEqual(['a', 'b', 'c']);
  });

  it('patches existing rows in place when content changed (speaker assignment)', () => {
    const prev = [mkRow('a', 0, { speakerId: null }), mkRow('b', 1000, { speakerId: null })];
    const delta = [mkRow('a', 0, { speakerId: 'sp1', speakerUpdatedAt: 999 })];
    const next = mergeTranscriptDelta(prev, delta);
    expect(next).not.toBe(prev);
    expect(next).toHaveLength(2);
    expect(next[0]?.speaker_id).toBe('sp1');
    expect(next[0]?.speaker_updated_at).toBe(999);
    // Untouched row keeps its reference.
    expect(next[1]).toBe(prev[1]);
  });

  it('returns the same reference when a delta row already matches the existing one', () => {
    const same = mkRow('a', 0, { speakerId: 'sp1', speakerUpdatedAt: 100 });
    const prev = [same];
    const delta = [{ ...same }];
    expect(mergeTranscriptDelta(prev, delta)).toBe(prev);
  });

  it('handles mixed delta (some new, some patches) without reordering existing rows', () => {
    const prev = [mkRow('a', 0), mkRow('b', 1000), mkRow('c', 2000)];
    const delta = [
      mkRow('b', 1000, { speakerId: 'sp2' }),
      mkRow('d', 3000),
      mkRow('a', 0, { speakerId: 'sp1' }),
    ];
    const next = mergeTranscriptDelta(prev, delta);
    expect(next.map((r) => r.id)).toEqual(['a', 'b', 'c', 'd']);
    expect(next[0]?.speaker_id).toBe('sp1');
    expect(next[1]?.speaker_id).toBe('sp2');
    expect(next[2]?.speaker_id).toBeNull();
  });

  it('drops malformed rows without ids gracefully', () => {
    const prev = [mkRow('a', 0)];
    const delta = [{ ...mkRow('', 0), id: '' }];
    expect(mergeTranscriptDelta(prev, delta)).toBe(prev);
  });
});

describe('segmentsEqual', () => {
  it('treats null vs undefined speaker fields as equal', () => {
    const a = mkRow('a', 0);
    const b = { ...mkRow('a', 0), speaker_id: undefined } as unknown as TranscriptSegment;
    expect(segmentsEqual(a, b)).toBe(true);
  });

  it('detects speaker assignment changes', () => {
    const a = mkRow('a', 0, { speakerId: null });
    const b = mkRow('a', 0, { speakerId: 'sp1' });
    expect(segmentsEqual(a, b)).toBe(false);
  });
});

describe('inheritSpeakerForPartial', () => {
  const PARTIAL_ID = 'partial:m1';

  it('returns null when prev is empty', () => {
    expect(inheritSpeakerForPartial([], PARTIAL_ID)).toBeNull();
  });

  it('returns null when no segment has a labelled speaker', () => {
    const prev = [mkRow('a', 0), mkRow('b', 1000)];
    expect(inheritSpeakerForPartial(prev, PARTIAL_ID)).toBeNull();
  });

  it('returns the most recent labelled speaker id', () => {
    const prev = [
      mkRow('a', 0, { speakerId: 'sp1' }),
      mkRow('b', 1000, { speakerId: 'sp2' }),
      mkRow('c', 2000, { speakerId: null }),
    ];
    expect(inheritSpeakerForPartial(prev, PARTIAL_ID)).toBe('sp2');
  });

  it('skips the in-flight partial row when scanning for a speaker', () => {
    const prev = [
      mkRow('a', 0, { speakerId: 'sp1' }),
      { ...mkRow(PARTIAL_ID, 1500, { speakerId: null }), id: PARTIAL_ID },
    ] as TranscriptSegment[];
    expect(inheritSpeakerForPartial(prev, PARTIAL_ID)).toBe('sp1');
  });

  it('falls back to camelCase speakerId when only the camel form is set', () => {
    const partialRow = {
      ...mkRow('a', 0),
      speaker_id: null,
      speakerId: 'sp-camel',
    } as TranscriptSegment;
    expect(inheritSpeakerForPartial([partialRow], PARTIAL_ID)).toBe('sp-camel');
  });
});

describe('applyPartialUpdate', () => {
  const PARTIAL_ID = 'partial:m1';

  it('appends the partial when none exists yet, preserving the speaker label', () => {
    const prev = [mkRow('a', 0, { speakerId: 'sp1' })];
    const partial = mkRow('p', 1500, { speakerId: 'sp1', text: 'hel' });
    const next = applyPartialUpdate(prev, partial, PARTIAL_ID);
    expect(next).toHaveLength(2);
    expect(next[1]?.id).toBe(PARTIAL_ID);
    expect(next[1]?.text).toBe('hel');
    expect(next[1]?.speaker_id).toBe('sp1');
  });

  it('replaces an existing partial in-place (one tail row at a time)', () => {
    const partialFirst = mkRow('p', 1500, { speakerId: 'sp1', text: 'hel' });
    const prev = applyPartialUpdate(
      [mkRow('a', 0, { speakerId: 'sp1' })],
      partialFirst,
      PARTIAL_ID
    );
    const partialSecond = mkRow('p', 1500, { speakerId: 'sp1', text: 'hello world' });
    const next = applyPartialUpdate(prev, partialSecond, PARTIAL_ID);
    expect(next).toHaveLength(2);
    expect(next.filter((r) => r.id === PARTIAL_ID)).toHaveLength(1);
    expect(next[1]?.text).toBe('hello world');
  });

  it('attributes an unlabelled partial to the most recent labelled segment', () => {
    const prev = [mkRow('a', 0, { speakerId: 'sp1' }), mkRow('b', 1000, { speakerId: 'sp2' })];
    const partial = mkRow('p', 1500, { speakerId: null, text: 'hel' });
    const next = applyPartialUpdate(prev, partial, PARTIAL_ID);
    expect(next[2]?.speaker_id).toBe('sp2');
  });

  it('keeps the partial speaker null when no prior labelled segment exists', () => {
    const partial = mkRow('p', 0, { speakerId: null, text: 'hel' });
    const next = applyPartialUpdate([], partial, PARTIAL_ID);
    expect(next[0]?.speaker_id).toBeNull();
  });

  it('preserves an explicit partial speaker, even when a different label dominates prev', () => {
    const prev = [mkRow('a', 0, { speakerId: 'sp1' })];
    const partial = mkRow('p', 1500, { speakerId: 'sp9', text: 'hel' });
    const next = applyPartialUpdate(prev, partial, PARTIAL_ID);
    expect(next[1]?.speaker_id).toBe('sp9');
  });
});
