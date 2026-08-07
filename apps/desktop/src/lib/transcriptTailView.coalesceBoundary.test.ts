import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { type Sentence, appendSegmentsToSentences } from './transcript.js';
import {
  coalesceTrailingProvisionalTurn,
  resolveLiveTurnViewState,
  tailPrefixCount,
} from './transcriptTailView.js';
import { LIVE_TURN_MAX_CHARS } from './transcriptTurns.js';

/**
 * LUM-0191, the reflow case that came from the *composition* of two correct
 * functions — and the composition no longer exists.
 *
 * ## What this file used to pin, and why it changed
 *
 * The live panes did not render the raw finals. They rendered
 * `coalesceTrailingProvisionalTurn`'s output, which merged a short unattributed
 * hole and the turn after it into the row above. Grouping ran on the raw finals
 * and never saw that merge, so the two paths judged the turn boundary against two
 * different rows: a merged row long enough to trip {@link LIVE_TURN_MAX_CHARS},
 * and the short raw final the words would actually be appended to. Three tests
 * here asserted that merge as a precondition — `expect(merged).toHaveLength(1)`,
 * `expect(display[0]?.endMs).toBe(9_000)` — and the `commitBoundary` parameter
 * exists to make the two agree.
 *
 * Those preconditions were right about the code at the time and they are now
 * false, deliberately. `coalesceTrailingProvisionalTurn` returns its input: the
 * decision it used to make at display time moved into `resolveTurnIdentities`,
 * which makes it on the vendor finals before any row is drawn, so a hole one
 * speaker's own talk surrounds never becomes a separate row and there is nothing
 * to merge afterwards. Read that function's comment for the measurements.
 *
 * So the tests are inverted rather than deleted: the display list handed to the
 * tail *is* the finals, which is the property that removes this whole class of
 * defect. What survives with real force is the second half — the stale-echo
 * guard must read the boundary a caller hands it and not the row on screen —
 * because `commitBoundary` is still a parameter any caller may pass, and a caller
 * that passes a row with a different `endMs` must not lose live speech.
 */

const isProvisional = (speakerId: string | null) => speakerId == null;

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

/** Unfinished opening of a turn: no terminal punctuation, so coalescing used to merge. */
const OPENING = 'a '.repeat(75).trim();
/** The turn that lands after the hole. Short on its own — this was the point. */
const AFTER_HOLE = `${'b '.repeat(40).trim()}.`;

const RAW_FINALS: Sentence[] = [
  sentence({
    id: 'turn-1',
    text: OPENING,
    speakerId: 'sp1',
    startMs: 1_000,
    endMs: 4_000,
    isComplete: false,
  }),
  sentence({ id: 'hole', text: 'um', speakerId: null, startMs: 4_200, endMs: 4_600 }),
  sentence({
    id: 'turn-2',
    text: AFTER_HOLE,
    speakerId: 'sp1',
    startMs: 4_800,
    endMs: 6_000,
  }),
];

const IN_FLIGHT: TranscriptSegment = {
  meeting_id: 'm',
  id: 'partial:m',
  text: 'and then the next thing I wanted to say',
  language: null,
  speaker_id: 'sp1',
  start_ms: 6_100,
  end_ms: 7_000,
};

function displayRows(finals: Sentence[]): Sentence[] {
  return coalesceTrailingProvisionalTurn(finals, isProvisional);
}

describe('live tail vs commit path across the provisional coalesce (LUM-0191)', () => {
  it('hands the tail the same rows the commit path will judge, with nothing merged', () => {
    // The inversion. This used to be
    // `expect(merged).toHaveLength(1)` plus
    // `expect(merged[0]?.text.length).toBeGreaterThanOrEqual(LIVE_TURN_MAX_CHARS)`,
    // establishing the over-long merged row the defect needed. Both are now
    // wrong because nothing merges, which is what removes the defect rather than
    // guarding against it.
    const display = displayRows(RAW_FINALS);
    expect(display, 'the display fold moved words between rows again').toBe(RAW_FINALS);
    expect(display).toHaveLength(3);
    expect(
      display[1]?.speakerId,
      'the hole was given a neighbour’s name at display time'
    ).toBeNull();
    expect(AFTER_HOLE.length).toBeLessThan(LIVE_TURN_MAX_CHARS);
  });

  it('renders the in-flight words on the row the committed final lands on', () => {
    const display = displayRows(RAW_FINALS);
    const commitBoundary = RAW_FINALS[RAW_FINALS.length - 1] ?? null;

    const tail = resolveLiveTurnViewState(display, IN_FLIGHT, commitBoundary);
    expect(tail.kind).toBe('append');
    const liveRowIndex = tailPrefixCount(display, tail);

    const committed = displayRows(
      appendSegmentsToSentences(RAW_FINALS, [{ ...IN_FLIGHT, id: 'final-of-partial' }])
    );
    const committedRowIndex = committed.findIndex((row) => row.text.includes(IN_FLIGHT.text));

    expect(committedRowIndex).toBeGreaterThanOrEqual(0);
    expect(liveRowIndex).toBe(committedRowIndex);
  });

  it('reaches the last row with or without the boundary, now that nothing merges', () => {
    // This was the differential that made the defect visible: 1 without the
    // boundary against 0 with it. Then length stopped ending a turn (LUM-0207)
    // and both forms agreed at 0. Now the fold no longer merges either, so the
    // row on screen and the commit boundary are the same object.
    //
    // Which is why the assertion here had to change again. It read
    //
    //   expect(tailPrefixCount(display, withoutBoundary))
    //     .toBe(tailPrefixCount(display, withBoundary));
    //
    // with a comment promising that "a future change that pulls them apart again
    // shows up here". It cannot. Line 103 of this file already asserts
    // `display === RAW_FINALS`, so `boundary` is the identical object to the row
    // `resolveLiveTurnViewState` picks when `commitBoundary` is omitted — the
    // function's own `commitBoundary ?? last` returns the same object on both
    // calls, and the assertion is `f(x) === f(x)`. An equality between two
    // readings of one value is not a differential; it is a tautology wearing one.
    //
    // Pinned to the concrete row instead, with the premise stated rather than
    // relied on. The value is what a reader sees: three unmerged finals, and the
    // in-flight words extend the last of them. A fold that merges again, or a
    // tail lane that gives the partial its own row, moves this number.
    const display = displayRows(RAW_FINALS);
    const boundary = RAW_FINALS[RAW_FINALS.length - 1] as Sentence;
    expect(
      boundary,
      'the premise this test rests on is gone: the boundary is no longer the row on screen'
    ).toBe(display[display.length - 1]);

    const withBoundary = resolveLiveTurnViewState(display, IN_FLIGHT, boundary);
    const withoutBoundary = resolveLiveTurnViewState(display, IN_FLIGHT);
    expect(tailPrefixCount(display, withBoundary), 'the in-flight words left the last row').toBe(2);
    expect(tailPrefixCount(display, withoutBoundary), 'the in-flight words left the last row').toBe(
      2
    );
  });

  it('judges the stale-echo guard against the boundary it was handed', () => {
    // The half that still earns its mechanism. `commitBoundary` is a parameter,
    // so a caller can still hand in a row whose `endMs` is not the row on
    // screen's — and both guards that read `endMs`, crossed-in-transit and
    // `appendedTailRow`'s echo test, must use the one they were handed. If they
    // read the on-screen row instead, a hypothesis whose end falls between the
    // two values is thrown away as already-committed audio and the speaker's
    // words never appear at all.
    //
    // The row with the inflated window used to be produced here by the fold
    // itself (`max(previous.endMs, next.endMs)` over a merged run). It is
    // constructed directly now, because that is the only way left to reach the
    // guard, and constructing it keeps the guard tested rather than retired.
    const onScreen: Sentence[] = [
      sentence({
        id: 'merged',
        text: `${OPENING} um ${AFTER_HOLE}`,
        speakerId: 'sp1',
        startMs: 1_000,
        endMs: 9_000,
        isComplete: true,
      }),
    ];
    const boundary = sentence({
      id: 'turn-2',
      text: AFTER_HOLE,
      speakerId: 'sp1',
      startMs: 4_800,
      endMs: 6_000,
    });
    expect(onScreen[0]?.endMs).toBe(9_000);
    expect(boundary.endMs).toBe(6_000);

    // A hypothesis ending at 7 s: past the committed turn, but inside the
    // on-screen row's inflated window.
    const straddling = { ...IN_FLIGHT, start_ms: 6_100, end_ms: 7_000 };

    const withBoundary = resolveLiveTurnViewState(onScreen, straddling, boundary);
    expect(withBoundary.kind).toBe('append');
    if (withBoundary.kind !== 'append') return;
    expect(
      withBoundary.sentence.text,
      'live speech was discarded as an echo of audio the committed turn never covered'
    ).toContain(IN_FLIGHT.text);

    // Without the boundary the on-screen row's window is what gets used, and the
    // words are swallowed. The differential is asserted rather than described, so
    // the parameter cannot be quietly dropped.
    const withoutBoundary = resolveLiveTurnViewState(onScreen, straddling);
    expect(withoutBoundary.kind).toBe('append');
    if (withoutBoundary.kind !== 'append') return;
    expect(withoutBoundary.sentence.text).not.toContain(IN_FLIGHT.text);
  });
});
