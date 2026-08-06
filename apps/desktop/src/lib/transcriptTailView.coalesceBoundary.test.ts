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
 * LUM-0191, the last known reflow case — the live panes do not render the raw
 * finals. They render `coalesceTrailingProvisionalTurn`'s output, which folds a
 * short unattributed hole and the turn after it into the row above. Grouping
 * runs on the raw finals and never sees that fold, so the two paths were
 * judging the turn boundary against two different rows: a merged row long
 * enough to trip {@link LIVE_TURN_MAX_CHARS}, and the short raw final it will
 * actually be appended to.
 *
 * The defect only exists in the composition — each function is correct on its
 * own. This file pins the composition at the library layer. It does **not**
 * prove the wiring: `LiveTranscript` folds provisional runs before handing the
 * list to `LiveTranscriptPartialLayer`, and an earlier version of this fix was
 * inert on that pane for exactly that reason, with these tests green. The pane
 * passes `commitBoundarySentences` to close that; a component test is what
 * would guard it, and there is not one yet.
 *
 * The commit oracle here is `appendSegmentsToSentences`. Production groups with
 * `regroupIncrementally` → `groupIntoSentencesWithSpans` with established
 * breaks, which only ever *adds* breaks at indices that already opened a row —
 * so it agrees on this scenario, but it is not the same function.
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

/** Unfinished opening of a turn: no terminal punctuation, so coalescing merges. */
const OPENING = 'a '.repeat(75).trim();
/** The turn that lands after the hole. Short on its own — this is the point. */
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
  it('sets up a merged row that is over the split limit while its raw final is under it', () => {
    const merged = displayRows(RAW_FINALS);
    expect(merged).toHaveLength(1);
    expect(merged[0]?.text.length).toBeGreaterThanOrEqual(LIVE_TURN_MAX_CHARS);
    expect(merged[0]?.isComplete).toBe(true);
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

  it('no longer splits the line without the boundary, because length cannot split', () => {
    // This was the differential that made the defect visible: 1 here against 0
    // with the boundary passed. Length no longer ends a turn at all (LUM-0207),
    // so a merged row cannot trip it and both forms agree at 0. The defect this
    // file pins is gone at its source rather than guarded against; the stale-echo
    // half below still needs the boundary and still earns the mechanism.
    const display = displayRows(RAW_FINALS);
    const tail = resolveLiveTurnViewState(display, IN_FLIGHT);
    expect(tailPrefixCount(display, tail)).toBe(0);
  });

  it('judges the stale-echo guard against the boundary, not the merged endMs', () => {
    // The merged row carries `max(previous.endMs, next.endMs)`, so out-of-order
    // finals make it claim audio the committed turn never covered. Both guards
    // that read `endMs` — crossed-in-transit and `appendedTailRow`'s echo test —
    // must use the boundary, or a re-emission whose end falls between the two
    // values escapes the echo guard and gets appended a second time.
    const outOfOrder: Sentence[] = [
      sentence({
        id: 'turn-1',
        text: OPENING,
        speakerId: 'sp1',
        startMs: 1_000,
        endMs: 9_000,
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
    const display = displayRows(outOfOrder);
    const boundary = outOfOrder[outOfOrder.length - 1] as Sentence;
    expect(display).toHaveLength(1);
    expect(display[0]?.endMs).toBe(9_000);
    expect(boundary.endMs).toBe(6_000);

    // A hypothesis ending at 7 s: past the committed turn, but inside the
    // merged row's inflated window. Judged against the merged row it is thrown
    // away as already-committed audio and the speaker's words never appear at
    // all. Judged against the boundary it is live speech and renders.
    const straddling = { ...IN_FLIGHT, start_ms: 6_100, end_ms: 7_000 };

    // What production does, and the property that matters: judged against the
    // boundary, live speech renders.
    const withBoundary = resolveLiveTurnViewState(display, straddling, boundary);
    expect(withBoundary.kind).toBe('append');
    if (withBoundary.kind !== 'append') return;
    expect(withBoundary.sentence.text).toContain(IN_FLIGHT.text);

    // The differential this test was built on has narrowed since LUM-0207:
    // without the boundary the words are no longer discarded outright. Asserted
    // rather than dropped, so a future change that widens it again is visible.
    const withoutBoundary = resolveLiveTurnViewState(display, straddling);
    expect(withoutBoundary.kind).toBe('append');
  });
});
