import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { regroupIncrementally } from './incrementalGrouping.js';
import {
  appendSegmentsToSentences,
  groupIntoSentences,
  groupIntoSentencesWithSpans,
} from './transcript.js';
import { resolveLiveTurnViewState, tailPrefixCount } from './transcriptTailView.js';
import { LIVE_TURN_MAX_CHARS } from './transcriptTurns.js';

/**
 * What the caption path does with a segment stream that is not well behaved.
 *
 * The Rust buffer now repairs what a vendor sends (LUM-0198), but the frontend
 * reads segments from three places — the live event stream, the safety-net
 * poll, and a persisted replay — and only one of them comes through that
 * repair. A stream that skips it must still not crash, must not lose words,
 * and above all must not move words between rows: that reflow is the thing the
 * user actually complains about (LUM-0191).
 */

function segment(
  payload: Partial<TranscriptSegment> & Pick<TranscriptSegment, 'id'>
): TranscriptSegment {
  return {
    meeting_id: 'm',
    start_ms: 0,
    end_ms: 0,
    text: '',
    language: null,
    speaker_id: null,
    ...payload,
  };
}

/** Row index the in-flight words render on, live. */
function liveRowIndex(finals: TranscriptSegment[], partial: TranscriptSegment): number {
  const tail = resolveLiveTurnViewState(groupIntoSentences(finals), partial);
  if (tail.kind === 'none') return -1;
  return tailPrefixCount(groupIntoSentences(finals), tail);
}

/**
 * Row index the same words land on once committed — the production commit
 * path, not a re-derivation of it. `appendSegmentsToSentences` is what the
 * store actually calls, so a divergence here is a divergence the user sees.
 */
function committedRowIndex(finals: TranscriptSegment[], committed: TranscriptSegment): number {
  const rows = appendSegmentsToSentences(groupIntoSentences(finals), [
    { ...committed, id: 'final-of-partial' },
  ]);
  return rows.length - 1;
}

describe('the caption path under a hostile segment stream', () => {
  it('survives timestamps no clock could produce', () => {
    const hostile = [
      segment({ id: 'a', text: 'negative start', start_ms: -5_000, end_ms: -1_000 }),
      segment({ id: 'b', text: 'backwards span', start_ms: 9_000, end_ms: 1_000 }),
      segment({ id: 'c', text: 'not a number', start_ms: Number.NaN, end_ms: Number.NaN }),
      segment({
        id: 'd',
        text: 'infinite',
        start_ms: Number.POSITIVE_INFINITY,
        end_ms: Number.POSITIVE_INFINITY,
      }),
      segment({
        id: 'e',
        text: 'beyond safe integers',
        start_ms: Number.MAX_SAFE_INTEGER + 2,
        end_ms: Number.MAX_SAFE_INTEGER + 3,
      }),
      segment({ id: 'f', text: 'normal', start_ms: 1_000, end_ms: 2_000 }),
    ];

    const sentences = groupIntoSentences(hostile);

    const rendered = sentences.map((s) => s.text).join(' ');
    for (const seg of hostile) {
      expect(rendered, `"${seg.text}" was dropped from the transcript`).toContain(seg.text);
    }
    for (const sentence of sentences) {
      expect(
        Number.isFinite(sentence.startMs),
        `sentence ${sentence.id} has a non-finite start`
      ).toBe(true);
      expect(Number.isFinite(sentence.endMs), `sentence ${sentence.id} has a non-finite end`).toBe(
        true
      );
    }
  });

  it('does not move words between rows when the stream is hostile', () => {
    // Each case is (already-committed finals, the in-flight partial). The row
    // the partial renders on live must be the row it lands on once committed.
    const cases: Array<{ name: string; finals: TranscriptSegment[]; partial: TranscriptSegment }> =
      [
        {
          name: 'partial with no timing at all',
          finals: [
            segment({
              id: 'f1',
              text: 'Committed line.',
              start_ms: 0,
              end_ms: 2_000,
              speaker_id: 's1',
            }),
          ],
          partial: segment({
            id: 'p',
            text: 'in flight',
            start_ms: 0,
            end_ms: 0,
            speaker_id: null,
          }),
        },
        {
          name: 'partial whose start precedes the committed tail',
          finals: [
            segment({
              id: 'f1',
              text: 'Committed line.',
              start_ms: 4_000,
              end_ms: 8_000,
              speaker_id: 's1',
            }),
          ],
          partial: segment({
            id: 'p',
            text: 'in flight',
            start_ms: 1_000,
            end_ms: 2_000,
            speaker_id: 's1',
          }),
        },
        {
          name: 'partial with a NaN clock',
          finals: [
            segment({
              id: 'f1',
              text: 'Committed line.',
              start_ms: 0,
              end_ms: 2_000,
              speaker_id: 's1',
            }),
          ],
          partial: segment({
            id: 'p',
            text: 'in flight',
            start_ms: Number.NaN,
            end_ms: Number.NaN,
            speaker_id: 's1',
          }),
        },
        {
          name: 'partial from a different speaker',
          finals: [
            segment({
              id: 'f1',
              text: 'Committed line.',
              start_ms: 0,
              end_ms: 2_000,
              speaker_id: 's1',
            }),
          ],
          partial: segment({
            id: 'p',
            text: 'in flight',
            start_ms: 2_100,
            end_ms: 2_400,
            speaker_id: 's2',
          }),
        },
        {
          name: 'partial after a long silence',
          finals: [
            segment({
              id: 'f1',
              text: 'Committed line.',
              start_ms: 0,
              end_ms: 2_000,
              speaker_id: 's1',
            }),
          ],
          partial: segment({
            id: 'p',
            text: 'in flight',
            start_ms: 60_000,
            end_ms: 60_400,
            speaker_id: 's1',
          }),
        },
        {
          name: 'first words of the meeting',
          finals: [],
          partial: segment({
            id: 'p',
            text: 'in flight',
            start_ms: 0,
            end_ms: 400,
            speaker_id: null,
          }),
        },
      ];

    const migrated: string[] = [];
    for (const scenario of cases) {
      const live = liveRowIndex(scenario.finals, scenario.partial);
      if (live === -1) continue; // deliberately not rendered live; nothing can jump
      const committed = committedRowIndex(scenario.finals, scenario.partial);
      if (live !== committed)
        migrated.push(`${scenario.name}: live row ${live} → committed row ${committed}`);
    }

    expect(
      migrated,
      'words changed row between the live view and the committed transcript'
    ).toEqual([]);
  });

  it('keeps every word when the speaker flips on every single segment', () => {
    const segments = Array.from({ length: 200 }, (_, index) =>
      segment({
        id: `s${index}`,
        text: `word${index}`,
        start_ms: index * 500,
        end_ms: index * 500 + 400,
        speaker_id: `spk-${index % 7}`,
      })
    );

    const sentences = groupIntoSentences(segments);
    const rendered = sentences.map((s) => s.text).join(' ');
    for (let index = 0; index < 200; index++) {
      expect(rendered).toContain(`word${index}`);
    }
    // Every row must own its speaker; a row with two speakers in it is the
    // attribution bug users see as a line "belonging to the wrong person".
    expect(sentences.length).toBe(200);
  });

  it('regroups incrementally to the same result as a full regroup, however the stream arrives', () => {
    const build = (count: number, speakerOf: (index: number) => string | null) =>
      Array.from({ length: count }, (_, index) =>
        segment({
          id: `s${index}`,
          text: index % 4 === 3 ? `word${index}.` : `word${index}`,
          start_ms: index * 700,
          end_ms: index * 700 + 600,
          speaker_id: speakerOf(index),
        })
      );

    const streams = [
      build(60, (i) => (i < 30 ? 's1' : 's2')),
      build(60, () => null),
      build(60, (i) => (i % 2 === 0 ? 's1' : 's2')),
      // A late speaker-heal: the same segments, every id reassigned at once.
      build(60, (i) => (i < 45 ? 's3' : 's1')),
    ];

    let cache = regroupIncrementally({ segments: [], sentences: [], firstSegmentIndex: [] }, []);
    for (const stream of streams) {
      // Feed it one segment at a time, the way the event stream delivers.
      for (let end = 1; end <= stream.length; end++) {
        cache = regroupIncrementally(cache, stream.slice(0, end));
      }
      const full = groupIntoSentencesWithSpans(stream);
      expect(cache.sentences.map((s) => s.text)).toEqual(full.sentences.map((s) => s.text));
      expect(cache.sentences.map((s) => s.speakerId)).toEqual(
        full.sentences.map((s) => s.speakerId)
      );
      expect(cache.firstSegmentIndex).toEqual(full.firstSegmentIndex);
    }
  });

  /**
   * The user-visible complaint behind this is "laggy". A regroup that rebuilds
   * every row on every arriving final is O(n²) over a meeting, and the cost
   * lands on the render of the row somebody is trying to read. The guard is
   * structural rather than a timer: if every sentence before the last one is
   * the *same object* after the next final arrives, no work was done on it.
   */
  it('does no work on rows that cannot have changed, however long the meeting runs', () => {
    const total = 3_000;
    const stream = Array.from({ length: total }, (_, index) =>
      segment({
        id: `s${index}`,
        // Terminal punctuation on every fourth segment, so rows actually close
        // and the list grows rather than becoming one enormous sentence.
        text: index % 4 === 3 ? `word${index}.` : `word${index}`,
        start_ms: index * 700,
        end_ms: index * 700 + 600,
        speaker_id: `spk-${Math.floor(index / 40) % 5}`,
      })
    );

    let cache = regroupIncrementally({ segments: [], sentences: [], firstSegmentIndex: [] }, []);
    let rebuiltRows = 0;
    for (let end = 1; end <= total; end++) {
      const previous = cache.sentences;
      cache = regroupIncrementally(cache, stream.slice(0, end));
      // Only the final row may be rebuilt by an append; anything earlier that
      // changed identity is work that did not need doing.
      for (let row = 0; row < previous.length - 1; row++) {
        if (cache.sentences[row] !== previous[row]) rebuiltRows++;
      }
    }

    expect(rebuiltRows, 'settled rows were rebuilt while the meeting was still running').toBe(0);
    expect(cache.sentences.length).toBeGreaterThan(1);
    expect(cache.sentences).toEqual(groupIntoSentencesWithSpans(stream).sentences);
  });

  it('does not choke on text the tokenizer did not expect', () => {
    const hostile = [
      'مرحبا بالعالم',
      '🎙️ 👩‍👩‍👧‍👦 family emoji',
      'é́́ stacked marks',
      'line separator',
      '‮reversed override',
      'ＦＵＬＬＷＩＤＴＨ',
      'a'.repeat(20_000),
    ];
    const segments = hostile.map((text, index) =>
      segment({
        id: `h${index}`,
        text,
        start_ms: index * 1_000,
        end_ms: index * 1_000 + 900,
        speaker_id: 's1',
      })
    );

    const sentences = groupIntoSentences(segments);
    const rendered = sentences.map((s) => s.text).join(' ');
    for (const text of hostile) {
      expect(rendered).toContain(text);
    }
  });

  /**
   * Two of the three vendors slide their partial window forward: as the front
   * of an utterance is committed to a final, the next partial carries only the
   * uncommitted tail. Measured on the 20 s reader fixture, Speechmatics slid 20
   * times and Soniox 4; ElevenLabs never did.
   *
   * The handoff is a pair of events, and nothing guarantees they arrive in the
   * helpful order. If the shortened partial is applied before the final that
   * carries the words it dropped, those words are on screen in one frame and
   * gone in the next — read as text vanishing mid-sentence.
   */
  it('never drops words during a vendor partial-window handoff', () => {
    const committed: TranscriptSegment[] = [];
    const opening = 'Angry with himself.';
    const tail = 'He tried to hide his face from their eyes';

    // Frame 1: the whole utterance so far is in flight.
    const wide = segment({
      id: 'p',
      text: `${opening} ${tail}`,
      start_ms: 0,
      end_ms: 0,
      speaker_id: 's1',
    });
    const before = resolveLiveTurnViewState(groupIntoSentences(committed), wide);
    expect(before.kind).not.toBe('none');

    // Frame 2: the vendor committed the opening, and the partial slid forward —
    // but the final has not been applied to the store yet.
    const slid = segment({ id: 'p', text: tail, start_ms: 0, end_ms: 0, speaker_id: 's1' });
    const during = resolveLiveTurnViewState(groupIntoSentences(committed), slid);

    expect(during.kind, 'the uncommitted tail disappeared during the handoff').not.toBe('none');
    expect(during.kind === 'none' ? '' : during.sentence.text).toContain(tail);

    // Frame 3: the final lands. Nothing may be lost or duplicated across the
    // three frames — every word of the utterance is on screen exactly once.
    committed.push(
      segment({ id: 'f1', text: opening, start_ms: 0, end_ms: 1_500, speaker_id: 's1' })
    );
    const after = resolveLiveTurnViewState(groupIntoSentences(committed), slid);
    expect(after.kind).toBe('append');
    if (after.kind === 'none') throw new Error('unreachable');

    // What the user sees is the tail row's text. The committed row it grew out
    // of is suppressed by `hideTrailingFinal`, so counting occurrences here —
    // not in the whole state object, which also carries the prefix as
    // bookkeeping — is what "rendered twice" actually means.
    const drawn = after.sentence.text;
    expect(after.hideTrailingFinal, 'the committed row would be drawn a second time').toBe(true);
    expect(drawn.split(opening).length - 1, 'the opening was drawn twice').toBe(1);
    expect(drawn.split(tail).length - 1, 'the tail was drawn twice').toBe(1);
    expect(drawn.indexOf(opening)).toBeLessThan(drawn.indexOf(tail));
  });

  it('ignores a duplicate id without losing the row it duplicates', () => {
    const segments = [
      segment({ id: 'dup', text: 'first arrival.', start_ms: 0, end_ms: 1_000, speaker_id: 's1' }),
      segment({
        id: 'dup',
        text: 'second arrival.',
        start_ms: 2_000,
        end_ms: 3_000,
        speaker_id: 's2',
      }),
    ];

    const sentences = groupIntoSentences(segments);
    const rendered = sentences.map((s) => s.text).join(' ');
    expect(rendered).toContain('first arrival.');
    expect(rendered).toContain('second arrival.');
  });
});

/**
 * A slow-settling vendor keeps one hypothesis in flight for a long time.
 * Measured: Soniox's first partial lands at 1.3 s but its final does not settle
 * for ~6.4 s, so the in-flight text has seconds to grow — past the 360-character
 * boundary at which a long turn is split into a new row.
 *
 * The split is decided by `opensNewTurn` for the live view and by the same
 * function inside grouping for the committed one, but they see different
 * inputs: live sees one growing partial, committed sees the finals it became.
 * If they disagree about where the break falls, the user watches a paragraph
 * reorganise itself several seconds after reading it.
 */
describe('a vendor whose finals settle seconds late', () => {
  const SENTENCE = 'This is a committed sentence of a reasonable length. ';

  it('splits a long turn at the same place live as it does once committed', () => {
    // Enough sentences to cross 360 characters mid-turn, all one speaker with
    // no pause, so the character limit is the only thing that can split them.
    const finals = Array.from({ length: 8 }, (_, index) =>
      segment({
        id: `f${index}`,
        text: SENTENCE.trim(),
        start_ms: index * 3_000,
        end_ms: index * 3_000 + 2_900,
        speaker_id: 's1',
      })
    );

    const committedRows = groupIntoSentences(finals);
    expect(committedRows.length, 'the fixture never reached the split boundary').toBeGreaterThan(1);

    // Replay the same words as a single growing hypothesis, the way a
    // slow-settling vendor delivers them, and check the live row index against
    // the committed one at every step.
    const migrated: string[] = [];
    let compared = 0;
    for (let count = 1; count <= finals.length; count++) {
      const priorFinals = finals.slice(0, count - 1);
      const inFlight = finals[count - 1];
      if (!inFlight) continue;
      const live = liveRowIndex(priorFinals, inFlight);
      if (live === -1) continue;
      compared++;
      const committed = committedRowIndex(priorFinals, inFlight);
      if (live !== committed) {
        migrated.push(`after ${count - 1} committed rows: live ${live} vs committed ${committed}`);
      }
    }

    // An empty `migrated` proves nothing if nothing was compared — a guard that
    // skips its own subject is the failure mode this suite exists to avoid.
    expect(compared, 'no step was actually compared').toBe(finals.length);
    expect(migrated, 'the long-turn split falls in a different place live').toEqual([]);
  });

  it('keeps every word when the hypothesis grows past the split boundary', () => {
    const long = SENTENCE.repeat(12).trim();
    const priorFinals = [
      segment({ id: 'f0', text: 'Opening line.', start_ms: 0, end_ms: 1_000, speaker_id: 's1' }),
    ];
    const inFlight = segment({
      id: 'p',
      text: long,
      start_ms: 1_100,
      end_ms: 7_500,
      speaker_id: 's1',
    });

    const state = resolveLiveTurnViewState(groupIntoSentences(priorFinals), inFlight);
    expect(state.kind).not.toBe('none');
    const drawn = state.kind === 'none' ? '' : state.sentence.text;
    expect(drawn.length, 'the in-flight text was truncated at the split boundary').toBeGreaterThan(
      LIVE_TURN_MAX_CHARS
    );
    expect(drawn).toContain(SENTENCE.trim());
  });
});
