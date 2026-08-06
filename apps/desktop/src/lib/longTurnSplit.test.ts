import { describe, expect, it } from 'vitest';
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

/**
 * The wiring these described was reverted. An independent review found that
 * putting `splitOverlongTurnText` into *grouping* broke `firstSegmentIndex`'s
 * strictly-increasing invariant and duplicated a long final permanently, and
 * that the live tail never reached the split at all once one final existed — so
 * the agreement these asserted was between one path that split and one that
 * could not. See LUM-0203.
 *
 * The rule itself was always sound, and it now has a caller: chapter markers use
 * it to place interior pips inside a turn, which since LUM-0207 can be a whole
 * lecture. That is a display-time read of the text, not a change to how rows are
 * grouped, so it does not revive any of the above.
 */
