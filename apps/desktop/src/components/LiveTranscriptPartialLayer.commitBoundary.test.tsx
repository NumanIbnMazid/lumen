// @vitest-environment happy-dom
/**
 * LUM-0191 — component wiring for immutable backend turn membership.
 *
 * The layer receives already-grouped current-format rows. It may mark
 * continuation chrome, but it must never fold an unresolved row into either
 * neighbour. A partial with the last row's key stays in that one row from live
 * text through finalization.
 */
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Suspense, act, startTransition, useLayoutEffect } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { UNKNOWN_SPEAKER_LABEL } from '../lib/speakerDisplay.js';
import {
  type Sentence,
  appendSegmentsToSentences,
  groupIntoSentences,
  speakerColor,
} from '../lib/transcript.js';
import { type TailViewState, coalesceTrailingProvisionalTurn } from '../lib/transcriptTailView.js';

const TURN_ONE = 'turn-11111111111111111111111111111111';
const TURN_HOLE = 'turn-22222222222222222222222222222222';
const TURN_TWO = 'turn-33333333333333333333333333333333';

const IN_FLIGHT: TranscriptSegment = {
  meeting_id: 'm',
  id: 'partial:m',
  text: 'and then the next thing I wanted to say',
  language: null,
  speaker_id: 'sp1',
  turn_key: TURN_TWO,
  start_ms: 6_100,
  end_ms: 7_000,
};

let currentPartial: TranscriptSegment = IN_FLIGHT;
type PartialTextListener = (text: string) => void;
interface PartialTextSubscription {
  meetingId: string;
  listener: PartialTextListener;
  active: boolean;
}
const activePartialSubscriptions = new Set<PartialTextSubscription>();
const retainedPartialSubscriptions: PartialTextSubscription[] = [];

vi.mock('../hooks/useTranscript.js', () => ({
  useTranscriptPartial: () => currentPartial,
  subscribeToPartialText: (meetingId: string, listener: PartialTextListener) => {
    const subscription = { meetingId, listener, active: true };
    activePartialSubscriptions.add(subscription);
    retainedPartialSubscriptions.push(subscription);
    return () => {
      subscription.active = false;
      activePartialSubscriptions.delete(subscription);
    };
  },
}));

const { LiveTranscriptPartialLayer } = await import('./LiveTranscriptPartialLayer.js');
const { useLiveTranscriptPartialTailTextRef } = await import('./LiveTranscriptPartialTail.js');

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  currentPartial = IN_FLIGHT;
  activePartialSubscriptions.clear();
  retainedPartialSubscriptions.length = 0;
  shouldSuspendPartialTail = false;
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});
afterEach(() => {
  act(() => root.unmount());
  container.remove();
});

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

function emitPartialText(meetingId: string, text: string): void {
  for (const subscription of activePartialSubscriptions) {
    if (subscription.meetingId === meetingId) subscription.listener(text);
  }
}

interface PartialTailProbeProps {
  meetingId: string;
  sentenceKey: string;
  prefix: string;
  hasPartial: boolean;
  pinPartialGrowth?: boolean;
  scrollRef?: { current: HTMLDivElement | null };
  atBottomRef?: { current: boolean };
  suppressUntilRef?: { current: number };
  onLayoutCommit?: () => void;
}

function PartialTailProbe({
  meetingId,
  sentenceKey,
  prefix,
  hasPartial,
  pinPartialGrowth = false,
  scrollRef,
  atBottomRef,
  suppressUntilRef,
  onLayoutCommit,
}: PartialTailProbeProps) {
  const structuralText = `${prefix} one`;
  const tail: TailViewState = {
    kind: 'append',
    sentence: sentence({
      id: sentenceKey,
      turnKey: sentenceKey,
      text: structuralText,
      speakerId: 'sp1',
      startMs: 1_000,
      endMs: 2_000,
      isComplete: false,
    }),
    committedPrefixText: prefix,
  };
  const textRef = useLiveTranscriptPartialTailTextRef({
    tail,
    hasPartial,
    initialRawPartialText: hasPartial ? structuralText : null,
    meetingId,
    ...(scrollRef ? { scrollRef } : {}),
    ...(atBottomRef ? { atBottomRef } : {}),
    ...(suppressUntilRef ? { suppressScrollHandlerUntilRef: suppressUntilRef } : {}),
    pinPartialGrowth,
  });
  useLayoutEffect(() => onLayoutCommit?.(), [onLayoutCommit]);
  return (
    <div data-transcript-line-key={sentenceKey}>
      <span ref={textRef}>{structuralText}</span>
    </div>
  );
}

let shouldSuspendPartialTail = false;
const unresolvedPartialTailRender = new Promise<never>(() => undefined);
function SuspendAfterPartialTail() {
  if (shouldSuspendPartialTail) throw unresolvedPartialTailRender;
  return null;
}

function partialTailTree(props: PartialTailProbeProps) {
  return (
    <Suspense fallback={null}>
      <PartialTailProbe {...props} />
      <SuspendAfterPartialTail />
    </Suspense>
  );
}

function installAnimationFrameHarness() {
  let nextFrameId = 0;
  const callbacks = new Map<number, FrameRequestCallback>();
  const pending = new Set<number>();
  const request = vi.spyOn(globalThis, 'requestAnimationFrame').mockImplementation((callback) => {
    const frameId = ++nextFrameId;
    callbacks.set(frameId, callback);
    pending.add(frameId);
    return frameId;
  });
  const cancel = vi.spyOn(globalThis, 'cancelAnimationFrame').mockImplementation((frameId) => {
    pending.delete(frameId);
  });
  return {
    callbacks,
    pending,
    request,
    cancel,
    run(frameId: number) {
      pending.delete(frameId);
      callbacks.get(frameId)?.(performance.now());
    },
    restore() {
      request.mockRestore();
      cancel.mockRestore();
    },
  };
}

function structuralPartialLayerTree(
  meetingId: string,
  scrollRef: { current: HTMLDivElement | null },
  atBottomRef: { current: boolean },
  suppressUntilRef: { current: number }
) {
  return (
    <LiveTranscriptPartialLayer
      meetingId={meetingId}
      isActive
      finalSentences={[]}
      commitBoundarySentences={[]}
      scrollRef={scrollRef}
      atBottomRef={atBottomRef}
      isLiveTailFollowMode
      suppressScrollHandlerUntilRef={suppressUntilRef}
      speakerContinuationMap={new Map()}
      shouldVirtualize={false}
      virtualWindow={{ firstIndex: 0, endIndex: 0, topSpacerPx: 0, bottomSpacerPx: 0 }}
      getLineProps={(line) => ({
        sentence: line.sentence,
        speakerName: 'Current speaker',
        color: speakerColor(line.sentence.speakerId, ['sp1']),
        displayMs: line.sentence.startMs,
        formatTime: () => '00:00',
        isLatest: false,
        isSpeakingNow: false,
      })}
    />
  );
}

/** Unfinished opening of a turn. */
const OPENING = 'a '.repeat(75).trim();
/** The current turn after the interruption. */
const AFTER_HOLE = `${'b '.repeat(40).trim()}.`;

/**
 * The raw keyed finals a pane hands down: one turn, a short unresolved
 * interruption, then the first speaker again. Membership keeps all three rows.
 */
const RAW_FINALS: Sentence[] = [
  sentence({
    id: TURN_ONE,
    turnKey: TURN_ONE,
    text: OPENING,
    speakerId: 'sp1',
    startMs: 1_000,
    endMs: 4_000,
    isComplete: false,
  }),
  sentence({
    id: TURN_HOLE,
    turnKey: TURN_HOLE,
    text: 'um',
    speakerId: null,
    startMs: 4_200,
    endMs: 4_600,
  }),
  sentence({
    id: TURN_TWO,
    turnKey: TURN_TWO,
    text: AFTER_HOLE,
    speakerId: 'sp1',
    startMs: 4_800,
    endMs: 6_000,
  }),
];

/** The pane's resolver: `sp1` is a named person, everything else is unresolved. */
const speakerName = (speakerId: string | null) =>
  speakerId === 'sp1' ? 'Ada Lovelace' : UNKNOWN_SPEAKER_LABEL;

function renderLayer(
  finalSentences: Sentence[],
  commitBoundarySentences: Sentence[],
  speakerContinuationMap: ReadonlyMap<string, string> = new Map()
) {
  const scrollRef = { current: null } as { current: HTMLDivElement | null };
  const atBottomRef = { current: false };
  const suppressScrollHandlerUntilRef = { current: 0 };
  act(() =>
    root.render(
      <LiveTranscriptPartialLayer
        meetingId="m"
        isActive={true}
        finalSentences={finalSentences}
        commitBoundarySentences={commitBoundarySentences}
        scrollRef={scrollRef}
        atBottomRef={atBottomRef}
        isLiveTailFollowMode={false}
        suppressScrollHandlerUntilRef={suppressScrollHandlerUntilRef}
        speakerContinuationMap={speakerContinuationMap}
        shouldVirtualize={false}
        virtualWindow={{ firstIndex: 0, endIndex: 0, topSpacerPx: 0, bottomSpacerPx: 0 }}
        getLineProps={(line) => ({
          sentence: line.sentence,
          speakerName: speakerName(line.sentence.speakerId),
          color: speakerColor(line.sentence.speakerId, ['sp1']),
          displayMs: line.sentence.startMs,
          formatTime: () => '00:00',
          isLatest: false,
          isSpeakingNow: false,
          speakerMetaTitle: 'Unidentified speaker',
        })}
      />
    )
  );
  const lines = Array.from(container.querySelectorAll('[data-transcript-line-key]'));
  return {
    prefixRows: lines.slice(0, -1),
    text: container.textContent ?? '',
  };
}

/** Where the committed final lands when its backend key matches the last row. */
function committedRowIndex(): number {
  const committed = appendSegmentsToSentences(RAW_FINALS, [
    { ...IN_FLIGHT, id: 'final-of-partial' },
  ]);
  return committed.findIndex((row) => row.text.includes(IN_FLIGHT.text));
}

describe('LiveTranscriptPartialLayer keyed membership wiring (LUM-0191)', () => {
  it('display-time provisional handling leaves every settled keyed row untouched', () => {
    const displayed = coalesceTrailingProvisionalTurn(RAW_FINALS, () => true);
    expect(displayed).toBe(RAW_FINALS);
    expect(displayed.map((row) => [row.id, row.text])).toEqual([
      [TURN_ONE, OPENING],
      [TURN_HOLE, 'um'],
      [TURN_TWO, AFTER_HOLE],
    ]);
    expect(committedRowIndex()).toBe(2);
  });

  it('keeps the matching in-flight words on the committed keyed row', () => {
    const { prefixRows, text } = renderLayer(RAW_FINALS, RAW_FINALS);

    // The matching last row is the mutable tail, so only the two rows before it
    // are stable prefix rows. Finalization keeps the same row index/key.
    expect(prefixRows).toHaveLength(committedRowIndex());
    expect(text).toContain(AFTER_HOLE);
    expect(text).toContain(IN_FLIGHT.text);
  });

  it('keeps a new keyed partial under one canonical-person paragraph', () => {
    const firstTurn = sentence({
      id: TURN_ONE,
      turnKey: TURN_ONE,
      text: 'The person begins a longer thought.',
      speakerId: 'cluster-a',
      startMs: 1_000,
      endMs: 3_000,
    });
    currentPartial = {
      ...IN_FLIGHT,
      id: 'partial:new-turn',
      turn_key: TURN_TWO,
      speaker_id: 'cluster-b',
      start_ms: 3_200,
      end_ms: 4_000,
    };
    const identities = new Map([
      ['cluster-a', 'profile:known-person'],
      ['cluster-b', 'profile:known-person'],
    ]);

    renderLayer([firstTurn], [firstTurn], identities);

    const paragraph = container.querySelector('article');
    expect(container.querySelectorAll('article')).toHaveLength(1);
    expect(paragraph?.querySelectorAll('[data-transcript-line-key]')).toHaveLength(2);
    expect(paragraph?.querySelectorAll('.lumen-transcript-speaker-name')).toHaveLength(1);
    expect(paragraph?.querySelectorAll('.lumen-transcript-turn-colon')).toHaveLength(1);
    expect(paragraph?.textContent).toContain(IN_FLIGHT.text);
  });

  it('keeps neighbour inference only in the wholly keyless legacy grouper', () => {
    const legacy = groupIntoSentences([
      {
        id: 'legacy-a',
        meeting_id: 'm',
        text: 'Alpha.',
        language: null,
        speaker_id: 'sp-a',
        start_ms: 0,
        end_ms: 1_000,
      },
      {
        id: 'legacy-hole',
        meeting_id: 'm',
        text: 'three opening words',
        language: null,
        speaker_id: null,
        start_ms: 1_000,
        end_ms: 1_600,
      },
      {
        id: 'legacy-b',
        meeting_id: 'm',
        text: 'Beta.',
        language: null,
        speaker_id: 'sp-b',
        start_ms: 1_600,
        end_ms: 2_500,
      },
    ]);
    expect(legacy.map((row) => [row.speakerId, row.text])).toEqual([
      ['sp-a', 'Alpha.'],
      ['sp-b', 'three opening words Beta.'],
    ]);
  });
});

describe('LiveTranscriptPartialTail concurrent commit authority', () => {
  const sentenceKey = 'turn-concurrent-partial-authority';
  const committedA: PartialTailProbeProps = {
    meetingId: 'meeting-a',
    sentenceKey,
    prefix: 'Committed',
    hasPartial: true,
  };

  it('keeps a never-committed same-key structural prefix out of the current subscriber', () => {
    act(() => root.render(partialTailTree(committedA)));
    act(() => emitPartialText('meeting-a', 'Committed two'));
    expect(container.textContent).toBe('Committed two');

    shouldSuspendPartialTail = true;
    act(() => {
      startTransition(() => root.render(partialTailTree({ ...committedA, prefix: 'Speculative' })));
    });
    expect(container.textContent).toBe('Committed two');

    act(() => emitPartialText('meeting-a', 'Committed three'));
    expect(container.textContent).toBe('Committed three');
    expect(activePartialSubscriptions.size).toBe(1);
  });

  it.each([
    {
      name: 'meeting replacement',
      speculative: {
        ...committedA,
        meetingId: 'meeting-b',
        prefix: 'Speculative meeting B',
      },
    },
    {
      name: 'settled lane',
      speculative: { ...committedA, prefix: 'Speculative settled', hasPartial: false },
    },
  ])('does not stall the current callback during abandoned $name work', ({ speculative }) => {
    act(() => root.render(partialTailTree(committedA)));
    act(() => emitPartialText('meeting-a', 'Committed two'));
    expect(container.textContent).toBe('Committed two');

    shouldSuspendPartialTail = true;
    act(() => {
      startTransition(() => root.render(partialTailTree(speculative)));
    });
    act(() => emitPartialText('meeting-a', 'Committed three'));

    expect(container.textContent).toBe('Committed three');
    expect(container.textContent).not.toContain('Speculative');
    expect(activePartialSubscriptions.size).toBe(1);
  });

  it('retires the old meeting and partial-lane callback in the layout commit barrier', () => {
    act(() => root.render(partialTailTree(committedA)));
    const oldMeetingSubscription = retainedPartialSubscriptions[0];
    expect(oldMeetingSubscription).toBeDefined();

    const invokeOldDuringMeetingCommit = vi.fn(() =>
      oldMeetingSubscription?.listener('Committed late meeting A')
    );
    act(() =>
      root.render(
        partialTailTree({
          ...committedA,
          meetingId: 'meeting-b',
          prefix: 'Meeting B',
          onLayoutCommit: invokeOldDuringMeetingCommit,
        })
      )
    );
    expect(invokeOldDuringMeetingCommit).toHaveBeenCalledTimes(1);
    expect(container.textContent).toBe('Meeting B one');
    expect(activePartialSubscriptions.size).toBe(1);
    oldMeetingSubscription?.listener('Committed later meeting A');
    expect(container.textContent).toBe('Meeting B one');

    const meetingBSubscription = retainedPartialSubscriptions.at(-1);
    act(() => emitPartialText('meeting-b', 'Meeting B two'));
    expect(container.textContent).toBe('Meeting B two');
    const invokePartialDuringSettledCommit = vi.fn(() =>
      meetingBSubscription?.listener('Meeting B late partial')
    );
    act(() =>
      root.render(
        partialTailTree({
          ...committedA,
          meetingId: 'meeting-b',
          prefix: 'Meeting B settled',
          hasPartial: false,
          onLayoutCommit: invokePartialDuringSettledCommit,
        })
      )
    );
    expect(invokePartialDuringSettledCommit).toHaveBeenCalledTimes(1);
    expect(container.textContent).toBe('Meeting B settled one');
    expect(activePartialSubscriptions.size).toBe(0);
    meetingBSubscription?.listener('Meeting B later partial');
    expect(container.textContent).toBe('Meeting B settled one');
  });

  it('bounds listeners and live-tail frames through 102 abandoned mixed renders', () => {
    let nextFrameId = 0;
    const pendingFrames = new Map<number, FrameRequestCallback>();
    const requestAnimationFrame = vi
      .spyOn(globalThis, 'requestAnimationFrame')
      .mockImplementation((callback) => {
        const frameId = ++nextFrameId;
        pendingFrames.set(frameId, callback);
        return frameId;
      });
    const scrollRef = { current: container };
    const atBottomRef = { current: true };
    const suppressUntilRef = { current: 0 };
    const committedWithFollow = {
      ...committedA,
      pinPartialGrowth: true,
      scrollRef,
      atBottomRef,
      suppressUntilRef,
    };

    try {
      act(() => root.render(partialTailTree(committedWithFollow)));
      act(() => emitPartialText('meeting-a', 'Committed two'));
      expect(container.textContent).toBe('Committed two');
      expect(pendingFrames.size).toBe(1);
      while (pendingFrames.size > 0) {
        const callbacks = [...pendingFrames.values()];
        pendingFrames.clear();
        act(() => {
          for (const callback of callbacks) callback(performance.now());
        });
      }
      expect(requestAnimationFrame).toHaveBeenCalledTimes(2);

      shouldSuspendPartialTail = true;
      for (let renderIndex = 0; renderIndex < 102; renderIndex++) {
        const speculative =
          renderIndex % 3 === 0
            ? { ...committedWithFollow, prefix: `Speculative structure ${renderIndex}` }
            : renderIndex % 3 === 1
              ? {
                  ...committedWithFollow,
                  meetingId: `speculative-meeting-${renderIndex}`,
                  prefix: `Speculative meeting ${renderIndex}`,
                }
              : {
                  ...committedWithFollow,
                  prefix: `Speculative settled ${renderIndex}`,
                  hasPartial: false,
                };
        act(() => {
          startTransition(() => root.render(partialTailTree(speculative)));
        });
      }

      expect(activePartialSubscriptions.size).toBe(1);
      expect(retainedPartialSubscriptions).toHaveLength(1);
      expect(pendingFrames.size).toBe(0);
      act(() => emitPartialText('meeting-a', 'Committed three'));
      expect(container.textContent).toBe('Committed three');
      expect(activePartialSubscriptions.size).toBe(1);
      expect(pendingFrames.size).toBe(1);
      while (pendingFrames.size > 0) {
        const callbacks = [...pendingFrames.values()];
        pendingFrames.clear();
        act(() => {
          for (const callback of callbacks) callback(performance.now());
        });
      }
      expect(requestAnimationFrame).toHaveBeenCalledTimes(4);
      act(() => root.render(null));
      expect(activePartialSubscriptions.size).toBe(0);
      expect(pendingFrames.size).toBe(0);
    } finally {
      requestAnimationFrame.mockRestore();
    }
  });
});

describe('LiveTranscriptPartialTail committed frame ownership', () => {
  const sentenceKey = 'turn-frame-owner';

  beforeEach(() => {
    Object.defineProperty(container, 'scrollHeight', { configurable: true, value: 800 });
    Object.defineProperty(container, 'clientHeight', { configurable: true, value: 200 });
    container.scrollTop = 0;
  });

  it('retires word-growth frames across meeting, lane, user-away and unmount boundaries', () => {
    const frames = installAnimationFrameHarness();
    const scrollRef = { current: container };
    const atBottomRef = { current: true };
    const suppressUntilRef = { current: 0 };
    const probe = (
      meetingId: string,
      prefix: string,
      hasPartial = true
    ): PartialTailProbeProps => ({
      meetingId,
      sentenceKey,
      prefix,
      hasPartial,
      pinPartialGrowth: true,
      scrollRef,
      atBottomRef,
      suppressUntilRef,
    });

    try {
      act(() => root.render(partialTailTree(probe('meeting-a', 'Meeting A'))));
      act(() => emitPartialText('meeting-a', 'Meeting A two'));
      expect(frames.request).toHaveBeenCalledTimes(1);
      const staleAOuter = frames.callbacks.get(1);

      act(() => root.render(partialTailTree(probe('meeting-b', 'Meeting B'))));
      expect(frames.cancel).toHaveBeenCalledWith(1);
      act(() => emitPartialText('meeting-b', 'Meeting B two'));
      expect(frames.request).toHaveBeenCalledTimes(2);
      staleAOuter?.(performance.now());
      expect(frames.request).toHaveBeenCalledTimes(2);
      expect(container.scrollTop).toBe(0);
      expect(suppressUntilRef.current).toBe(0);

      frames.run(2);
      expect(frames.request).toHaveBeenCalledTimes(3);
      atBottomRef.current = false;
      frames.run(3);
      expect(container.scrollTop).toBe(0);
      expect(suppressUntilRef.current).toBe(0);

      atBottomRef.current = true;
      act(() => emitPartialText('meeting-b', 'Meeting B three'));
      expect(frames.request).toHaveBeenCalledTimes(4);
      frames.run(4);
      expect(frames.request).toHaveBeenCalledTimes(5);
      const staleBInner = frames.callbacks.get(5);
      act(() => root.render(partialTailTree(probe('meeting-b', 'Meeting B settled', false))));
      expect(frames.cancel).toHaveBeenCalledWith(5);
      staleBInner?.(performance.now());
      expect(container.scrollTop).toBe(0);
      expect(suppressUntilRef.current).toBe(0);

      act(() => root.render(partialTailTree(probe('meeting-b', 'Meeting B current'))));
      act(() => emitPartialText('meeting-b', 'Meeting B current two'));
      expect(frames.request).toHaveBeenCalledTimes(6);
      frames.run(6);
      const staleUnmountedInner = frames.callbacks.get(7);
      act(() => root.render(null));
      expect(frames.cancel).toHaveBeenCalledWith(7);
      staleUnmountedInner?.(performance.now());
      expect(container.scrollTop).toBe(0);
      expect(activePartialSubscriptions.size).toBe(0);
      expect(frames.pending.size).toBe(0);
    } finally {
      frames.restore();
    }
  });

  it('retires structural tail frames and lets the replacement schedule immediately', () => {
    const frames = installAnimationFrameHarness();
    const scrollRef = { current: container };
    const atBottomRef = { current: true };
    const suppressUntilRef = { current: 0 };
    try {
      currentPartial = { ...IN_FLIGHT, meeting_id: 'meeting-a', turn_key: sentenceKey };
      act(() =>
        root.render(
          structuralPartialLayerTree('meeting-a', scrollRef, atBottomRef, suppressUntilRef)
        )
      );
      expect(frames.request).toHaveBeenCalledTimes(1);
      const staleAOuter = frames.callbacks.get(1);

      currentPartial = {
        ...IN_FLIGHT,
        meeting_id: 'meeting-b',
        turn_key: sentenceKey,
        text: 'Meeting B structural partial',
      };
      act(() =>
        root.render(
          structuralPartialLayerTree('meeting-b', scrollRef, atBottomRef, suppressUntilRef)
        )
      );
      expect(frames.cancel).toHaveBeenCalledWith(1);
      expect(frames.request).toHaveBeenCalledTimes(2);
      staleAOuter?.(performance.now());
      expect(frames.request).toHaveBeenCalledTimes(2);
      expect(container.scrollTop).toBe(0);

      frames.run(2);
      expect(frames.request).toHaveBeenCalledTimes(3);
      const staleSentenceInner = frames.callbacks.get(3);
      currentPartial = {
        ...currentPartial,
        id: 'partial:meeting-b-next',
        turn_key: 'turn-frame-owner-next',
        text: 'Meeting B next sentence',
      };
      act(() =>
        root.render(
          structuralPartialLayerTree('meeting-b', scrollRef, atBottomRef, suppressUntilRef)
        )
      );
      expect(frames.cancel).toHaveBeenCalledWith(3);
      staleSentenceInner?.(performance.now());
      expect(container.scrollTop).toBe(0);
      expect(suppressUntilRef.current).toBe(0);
    } finally {
      frames.restore();
    }
  });
});

/**
 * The test above renders the layer with props this file writes, so it cannot
 * see which list a *pane* chooses to hand down — and that choice is the whole
 * of both prior regressions on this ticket. No test renders `LiveTranscript`
 * (`HomeLiveCaptions.test.tsx` mocks it away), so revert the one line that
 * feeds the layer and nothing goes red.
 *
 * A source lock keeps pane inputs raw. Backend-key grouping is the only
 * current-format membership authority, so no pane may pre-fold the list by
 * display names before it reaches the layer.
 */
describe('no pane hands the layer a pre-folded list (source lock)', () => {
  const here = dirname(fileURLToPath(import.meta.url));

  for (const file of ['LiveTranscript.tsx', 'LiveTranscriptCaptionCore.tsx']) {
    it(`${file} passes raw grouped finals and a raw commit boundary`, () => {
      const source = readFileSync(join(here, file), 'utf8');
      const element = source.slice(source.indexOf('<LiveTranscriptPartialLayer'));
      expect(element, `${file} must render <LiveTranscriptPartialLayer`).not.toBe('');

      for (const prop of ['finalSentences', 'commitBoundarySentences']) {
        const match = element.match(new RegExp(`${prop}=\\{([A-Za-z0-9_]+)\\}`));
        expect(match, `${file}: <LiveTranscriptPartialLayer needs an explicit ${prop}`).not.toBe(
          null
        );
        const identifier = match?.[1] ?? '';

        const declarationStart = source.indexOf(`const ${identifier} =`);
        expect(
          declarationStart,
          `${file}: cannot find where ${identifier} is declared`
        ).toBeGreaterThan(-1);
        const nextDeclaration = source.indexOf('\n  const ', declarationStart + 1);
        const declaration = source.slice(
          declarationStart,
          nextDeclaration > declarationStart ? nextDeclaration : source.length
        );

        expect(
          declaration.includes('coalesce'),
          `${file}: ${prop} is ${identifier}, which is already coalesced. Current-format membership comes from backend turn keys, not display-time neighbours.`
        ).toBe(false);
      }
    });
  }
});
