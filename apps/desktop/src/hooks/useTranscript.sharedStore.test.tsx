// @vitest-environment happy-dom
/**
 * Regression test for SessionDetail tab-swap hangs on long sessions.
 *
 * Before this change, every tab that called `useTranscript(meetingId)` issued
 * its own `get_transcript_segments` IPC against SQLite under the global mutex.
 * Switching between Transcript and Audio Playback tabs on a long recording
 * therefore triggered a fresh O(N) read every click — the UI froze for a few
 * seconds while the read held the mutex.
 *
 * The shared store fixes that:
 *   1. Two simultaneous consumers (same meetingId) share ONE snapshot fetch.
 *   2. A consumer unmount + remount within the 5s warm window does NOT re-fetch
 *      (rapid tab-swap stays in cache).
 */
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

interface InvokeCall {
  cmd: string;
  args: Record<string, unknown> | undefined;
}
const invokeCalls: InvokeCall[] = [];

interface SegmentMock {
  id: string;
  meeting_id: string;
  start_ms: number;
  end_ms: number;
  text: string;
  language: string | null;
  created_at: number;
  turn_key?: string | null;
}

type EventCallback = (event: { payload: unknown }) => void;
const eventListeners = new Map<string, Set<EventCallback>>();
let tauriRuntime = false;

const TURN_A = 'turn-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';
const TURN_B = 'turn-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb';

/** Per-call queue of fake snapshot replies — `[]` simulates a racing empty fetch. */
const snapshotReplies = new Map<string, SegmentMock[][]>();

function nextSnapshotReply(meetingId: string): SegmentMock[] {
  const queue = snapshotReplies.get(meetingId);
  if (!queue || queue.length === 0) {
    // Default: one row, populated.
    return [
      {
        id: 's1',
        meeting_id: meetingId,
        start_ms: 0,
        end_ms: 1000,
        text: 'hello',
        language: 'en',
        created_at: 100,
      },
    ];
  }
  const first = queue[0];
  if (queue.length > 1) queue.shift();
  return first ?? [];
}

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: Record<string, unknown>) => {
    invokeCalls.push({ cmd, args });
    if (cmd === 'get_transcript_segments') {
      return Promise.resolve(nextSnapshotReply((args?.meeting_id as string) ?? ''));
    }
    if (cmd === 'get_transcript_segments_since') {
      return Promise.resolve([]);
    }
    return Promise.resolve(undefined);
  }),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((eventName: string, callback: EventCallback) => {
    const callbacks = eventListeners.get(eventName) ?? new Set<EventCallback>();
    callbacks.add(callback);
    eventListeners.set(eventName, callbacks);
    return Promise.resolve(() => callbacks.delete(callback));
  }),
}));

// Most cases use the non-Tauri branch. The pending-partial race enables the
// mocked event channel for one test.
vi.mock('../lib/tauriRuntime.js', () => ({
  isTauriRuntime: () => tauriRuntime,
}));

import { useTranscript } from './useTranscript.js';

function Probe({ id, cloudStamp }: { id: string; cloudStamp?: number | null }) {
  const { segments, partialSegment } = useTranscript(id, {
    cloudLastSyncedAtUnixMs: cloudStamp ?? null,
  });
  return (
    <div
      data-segments={segments.length}
      data-meeting={id}
      data-partial-text={partialSegment?.text ?? ''}
      data-final-text={segments.map((seg) => seg.text).join('|')}
    />
  );
}

function readSegmentCount(container: HTMLDivElement, id: string): number {
  const el = container.querySelector(`[data-meeting="${id}"]`);
  return el ? Number(el.getAttribute('data-segments') ?? '0') : -1;
}

async function flush() {
  await act(async () => {
    await new Promise<void>((r) => setTimeout(r, 0));
  });
}

function countFetches(meetingId: string): number {
  return invokeCalls.filter(
    (c) => c.cmd === 'get_transcript_segments' && (c.args?.meeting_id as string) === meetingId
  ).length;
}

function emitEvent(eventName: string, payload: unknown): void {
  for (const callback of eventListeners.get(eventName) ?? []) callback({ payload });
}

function finalText(container: HTMLDivElement, id: string): string {
  return container.querySelector(`[data-meeting="${id}"]`)?.getAttribute('data-final-text') ?? '';
}

function partialText(container: HTMLDivElement, id: string): string {
  return container.querySelector(`[data-meeting="${id}"]`)?.getAttribute('data-partial-text') ?? '';
}

describe('useTranscript shared store', () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    invokeCalls.length = 0;
    snapshotReplies.clear();
    eventListeners.clear();
    tauriRuntime = false;
    vi.restoreAllMocks();
    Object.defineProperty(document, 'visibilityState', { configurable: true, value: 'visible' });
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
  });

  afterEach(async () => {
    tauriRuntime = false;
    Object.defineProperty(document, 'visibilityState', { configurable: true, value: 'visible' });
    await act(async () => {
      root.unmount();
    });
    container.remove();
    // Let any pending dispose timers run to keep tests isolated.
    await new Promise<void>((r) => setTimeout(r, 10));
  });

  it('only fetches the transcript once when two consumers mount for the same meeting', async () => {
    await act(async () => {
      root.render(
        <>
          <Probe id="m-shared" />
          <Probe id="m-shared" />
        </>
      );
    });
    await flush();
    expect(countFetches('m-shared')).toBe(1);
  });

  it('does not re-fetch on rapid unmount/remount within the warm window', async () => {
    await act(async () => {
      root.render(<Probe id="m-warm" />);
    });
    await flush();
    expect(countFetches('m-warm')).toBe(1);

    // Tab swap away — remove consumer
    await act(async () => {
      root.render(<div />);
    });
    await flush();

    // Tab swap back — remount consumer
    await act(async () => {
      root.render(<Probe id="m-warm" />);
    });
    await flush();

    // No additional fetch — the cached snapshot was reused.
    expect(countFetches('m-warm')).toBe(1);
  });

  it('fetches independently for different meeting ids', async () => {
    await act(async () => {
      root.render(
        <>
          <Probe id="m-a" />
          <Probe id="m-b" />
        </>
      );
    });
    await flush();
    expect(countFetches('m-a')).toBe(1);
    expect(countFetches('m-b')).toBe(1);
  });

  it('keeps cached segments when a later snapshot returns empty (racing refetch)', async () => {
    // First snapshot returns one row, the cloud-sync triggered refetch returns
    // empty (simulating SQLite materialiser not done yet / cloud doc not pulled).
    snapshotReplies.set('m-race', [
      [
        {
          id: 's1',
          meeting_id: 'm-race',
          start_ms: 0,
          end_ms: 1000,
          text: 'hello',
          language: 'en',
          created_at: 100,
        },
      ],
      [],
    ]);

    await act(async () => {
      root.render(<Probe id="m-race" cloudStamp={1} />);
    });
    await flush();
    expect(readSegmentCount(container, 'm-race')).toBe(1);

    // Bump the cloud stamp — triggers a second `get_transcript_segments` that
    // resolves to []. The store must keep the previously-cached row instead of
    // blanking the UI to the empty-state.
    await act(async () => {
      root.render(<Probe id="m-race" cloudStamp={2} />);
    });
    await flush();
    expect(countFetches('m-race')).toBeGreaterThanOrEqual(2);
    expect(readSegmentCount(container, 'm-race')).toBe(1);
  });

  /**
   * A vendor can split one word across two finals. The backend joins the
   * second half onto the first half's row and re-emits that row, longer.
   *
   * The store used to drop anything whose id it had already seen, so the rest
   * of the word vanished for the whole of live capture and came back only on
   * the next full read — the reader watched "inc" sit there while somebody
   * said "inclined".
   */
  it('replaces a final that came back longer, so a rejoined word is not lost', async () => {
    tauriRuntime = true;
    snapshotReplies.set('m-grow', [[]]);
    await act(async () => {
      root.render(<Probe id="m-grow" />);
    });
    await flush();

    await act(async () => {
      emitEvent('transcript-segment', {
        id: 'final-grow',
        meeting_id: 'm-grow',
        start_ms: 1_000,
        end_ms: 2_000,
        text: 'I was inc',
        language: 'en',
        turn_key: TURN_A,
        created_at: 100,
      });
    });
    expect(finalText(container, 'm-grow')).toBe('I was inc');

    await act(async () => {
      emitEvent('transcript-segment', {
        id: 'final-grow',
        meeting_id: 'm-grow',
        start_ms: 1_000,
        end_ms: 3_000,
        text: 'I was inclined to agree',
        language: 'en',
        turn_key: TURN_A,
        created_at: 100,
      });
    });
    expect(finalText(container, 'm-grow')).toBe('I was inclined to agree');
    expect(readSegmentCount(container, 'm-grow')).toBe(1);
  });

  /**
   * The counterweight, and the reason the check is "grew" rather than "differs".
   * A retried socket re-sends an identical final, and printing it twice is the
   * defect the id guard exists to stop.
   */
  it('still ignores a replayed final that did not grow', async () => {
    tauriRuntime = true;
    snapshotReplies.set('m-replay', [[]]);
    await act(async () => {
      root.render(<Probe id="m-replay" />);
    });
    await flush();

    const replayed = {
      id: 'final-replay',
      meeting_id: 'm-replay',
      start_ms: 1_000,
      end_ms: 2_000,
      text: 'the socket retried this line',
      language: 'en',
      turn_key: TURN_A,
      created_at: 100,
    };
    await act(async () => {
      emitEvent('transcript-segment', replayed);
      emitEvent('transcript-segment', replayed);
    });

    expect(readSegmentCount(container, 'm-replay')).toBe(1);
    expect(finalText(container, 'm-replay')).toBe('the socket retried this line');
  });

  it('cannot resurrect a matching pending partial after its final commits', async () => {
    tauriRuntime = true;
    const queuedRaf: { current: FrameRequestCallback | null } = { current: null };
    const requestAnimationFrame = vi
      .spyOn(globalThis, 'requestAnimationFrame')
      .mockImplementation((callback) => {
        queuedRaf.current = callback;
        return 77;
      });
    const cancelAnimationFrame = vi
      .spyOn(globalThis, 'cancelAnimationFrame')
      .mockImplementation(() => {});

    await act(async () => {
      root.render(<Probe id="m-pending" />);
    });
    await flush();

    await act(async () => {
      emitEvent('transcript-partial', {
        id: 'vendor-partial-a',
        meeting_id: 'm-pending',
        start_ms: 1_000,
        end_ms: 1_500,
        text: 'applied A',
        language: 'en',
        speaker_id: 'speaker-a',
        turn_key: TURN_A,
      });
    });
    expect(partialText(container, 'm-pending')).toBe('applied A');

    Object.defineProperty(document, 'visibilityState', { configurable: true, value: 'hidden' });
    await act(async () => {
      emitEvent('transcript-partial', {
        id: 'vendor-partial-b',
        meeting_id: 'm-pending',
        start_ms: 1_400,
        end_ms: 2_200,
        text: 'pending B',
        language: 'en',
        speaker_id: 'speaker-b',
        turn_key: TURN_B,
      });
    });
    expect(queuedRaf.current).not.toBeNull();
    expect(partialText(container, 'm-pending')).toBe('applied A');

    await act(async () => {
      emitEvent('transcript-segment', {
        id: 'final-b',
        meeting_id: 'm-pending',
        start_ms: 1_400,
        end_ms: 2_200,
        text: 'pending B',
        language: 'en',
        speaker_id: 'speaker-b',
        turn_key: TURN_B,
        created_at: 200,
      });
    });
    expect(cancelAnimationFrame).toHaveBeenCalledWith(77);
    expect(partialText(container, 'm-pending')).toBe('applied A');

    const callback = queuedRaf.current;
    if (!callback) throw new Error('expected queued animation-frame callback');
    await act(async () => callback(16));
    expect(partialText(container, 'm-pending')).toBe('applied A');
    expect(readSegmentCount(container, 'm-pending')).toBe(3);

    requestAnimationFrame.mockRestore();
    cancelAnimationFrame.mockRestore();
  });
});
