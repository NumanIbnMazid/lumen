import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { groupIntoSentences } from './transcript.js';
import { resolveLiveTurnViewState } from './transcriptTailView.js';
import { LIVE_TURN_MAX_CHARS, splitOverlongTurnText } from './transcriptTurns.js';

/**
 * LUM-0203 — reported from a live ElevenLabs session:
 *
 * > Live transcription is slow and not runtime. Also transcription appears as
 * > bulk.
 *
 * Measured, ElevenLabs sent 20 partials and exactly one final over 20 s of
 * speech, so a whole turn arrives as one segment. `opensNewTurn` can only split
 * *between* segments, and the character limit fires only when the current row is
 * complete — which a still-growing row never is. Twenty seconds render as one
 * wall of text.
 *
 * This is the rule that fixes it. It is **not yet wired into grouping**: the
 * live tail view returns a single row, so splitting the committed side alone
 * would make the two disagree and reintroduce the reflow this work exists to
 * remove. See the ticket for what the tail view needs first.
 */

const SENTENCE = 'The migration is on track and the release is unblocked. ';

describe('splitting a turn that is too long to read as one row', () => {
  it('breaks a long stretch of speech into several rows', () => {
    const bulk = SENTENCE.repeat(20).trim();
    expect(bulk.length).toBeGreaterThan(LIVE_TURN_MAX_CHARS * 2);

    const rows = splitOverlongTurnText(bulk);

    expect(rows.length, 'twenty seconds of speech stayed as one row').toBeGreaterThan(1);
    expect(rows.join(' '), 'the split lost or duplicated words').toBe(bulk);
  });

  it('breaks only at sentence boundaries', () => {
    for (const row of splitOverlongTurnText(SENTENCE.repeat(20).trim())) {
      expect(row.startsWith('The migration'), `a row began mid-clause: "${row.slice(0, 40)}"`).toBe(
        true
      );
      expect(row.trimEnd().endsWith('.')).toBe(true);
    }
  });

  it('leaves a short turn alone', () => {
    const short = SENTENCE.trim();
    expect(splitOverlongTurnText(short)).toEqual([short]);
  });

  it('returns a long turn whole when it has no sentence boundary to break at', () => {
    // Better an over-long row than one cut somewhere arbitrary — and this is the
    // normal case for a recogniser that has not punctuated yet, or a language
    // this rule does not know how to segment.
    const unbroken = 'word '.repeat(200).trim();
    expect(splitOverlongTurnText(unbroken)).toEqual([unbroken]);
  });

  it('keeps a closing quotation mark with the sentence it ends', () => {
    const quoted = `${'He said "the migration is done." '.repeat(20)}`.trim();
    for (const row of splitOverlongTurnText(quoted)) {
      expect(row.startsWith('He said')).toBe(true);
    }
  });
});

describe('the live view and the committed transcript agree about the split', () => {
  const segment = (text: string): TranscriptSegment => ({
    id: 'bulk',
    meeting_id: 'm',
    start_ms: 0,
    end_ms: 20_000,
    text,
    language: 'en',
    speaker_id: 'spk-1',
  });

  /**
   * The whole reason the committed-side split was held back until the tail view
   * could carry preceding rows: if the hypothesis renders as one row and its
   * final renders as several, every word after the first break moves the moment
   * it commits — the reflow this work exists to remove, recreated by the fix for
   * a different complaint.
   */
  it('places the same breaks in an over-long hypothesis as in the final it becomes', () => {
    const bulk = SENTENCE.repeat(20).trim();

    const live = resolveLiveTurnViewState([], segment(bulk));
    expect(live.kind).toBe('append');
    if (live.kind === 'none') throw new Error('unreachable');
    const liveRows = [...(live.precedingRows ?? []), live.sentence];

    const committedRows = groupIntoSentences([segment(bulk)]);

    expect(liveRows.length, 'the hypothesis rendered as one row').toBeGreaterThan(1);
    expect(
      liveRows.map((row) => row.text),
      'the hypothesis splits differently from the final it becomes'
    ).toEqual(committedRows.map((row) => row.text));
    // Row identity has to match too, or React re-keys every row at commit.
    expect(liveRows.map((row) => row.id)).toEqual(committedRows.map((row) => row.id));
  });

  it('keeps a drawn break in place as the hypothesis keeps growing', () => {
    const grown: string[][] = [];
    for (const repeats of [12, 16, 20, 24]) {
      const state = resolveLiveTurnViewState([], segment(SENTENCE.repeat(repeats).trim()));
      if (state.kind === 'none') throw new Error('unreachable');
      grown.push((state.precedingRows ?? []).map((row) => row.text));
    }

    // Each growth step may add rows above the tail; it must never rewrite one
    // already drawn, or the reader watches the paragraph re-cut itself.
    for (let step = 1; step < grown.length; step++) {
      const before = grown[step - 1] ?? [];
      const after = grown[step] ?? [];
      expect(after.slice(0, before.length), `growth step ${step} re-cut a drawn row`).toEqual(
        before
      );
    }
  });
});

describe('a sentence longer than the limit', () => {
  it('breaks at the next boundary instead of abandoning the split', () => {
    // Measured while choosing a threshold: a 345-character passage produced one
    // row at a 120-character limit and three at 160, because its first sentence
    // ended at 134. Giving up when nothing ends before the limit threw away the
    // whole split, which is worse than a row slightly over it.
    const long = `${'a'.repeat(LIVE_TURN_MAX_CHARS + 40)}. Then a short one. And another one here.`;
    const rows = splitOverlongTurnText(long);

    expect(rows.length, 'the split was abandoned').toBeGreaterThan(1);
    expect(rows[0]?.endsWith('.')).toBe(true);
    expect(rows.join(' ')).toBe(long);
  });
});
