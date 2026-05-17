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
}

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
  listen: vi.fn(() => Promise.resolve(() => {})),
}));

// Force the non-Tauri branch in the hook: the runtime check guards the event
// listeners, which we don't need in this unit test.
vi.mock('../lib/tauriRuntime.js', () => ({
  isTauriRuntime: () => false,
}));

import { useTranscript } from './useTranscript.js';

function Probe({ id, cloudStamp }: { id: string; cloudStamp?: number | null }) {
  const { segments } = useTranscript(id, { cloudLastSyncedAtUnixMs: cloudStamp ?? null });
  return <div data-segments={segments.length} data-meeting={id} />;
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

describe('useTranscript shared store', () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    invokeCalls.length = 0;
    snapshotReplies.clear();
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
  });

  afterEach(async () => {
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
});
