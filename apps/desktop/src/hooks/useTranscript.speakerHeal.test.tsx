// @vitest-environment happy-dom
/**
 * Regression test for LUM-0101 G1: an already-rendered transcript row whose
 * speaker label heals (a vendor re-label merge, or print-overlap consolidation)
 * must relabel LIVE, not just after the recording stops.
 *
 * `speaker-updated` fires on every committed turn, so the frontend throttles it
 * to a no-op while `activeRefcount > 0` (live) to avoid re-polling SQLite on
 * every diarization label — see the comment in `subscribeEvents`. But that same
 * throttle silently swallowed the rare "two clusters actually merged" case too,
 * so a healed row stayed wrong for the rest of the live session.
 *
 * The engine now emits a second, distinct `speaker-heal` event ONLY when a merge
 * actually happened (at most a handful of times per session). This test proves
 * the frontend always refreshes the live snapshot on `speaker-heal`, even
 * while recording, while still throttling the routine `speaker-updated`
 * event. A delta poll is not enough: a local repair can update an old row
 * after a newer final has advanced the incremental cursor past it.
 */
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const invokeCalls: { cmd: string; args: Record<string, unknown> | undefined }[] = [];
const listenHandlers = new Map<string, ((event: { payload: unknown }) => void)[]>();

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: Record<string, unknown>) => {
    invokeCalls.push({ cmd, args });
    if (cmd === 'get_transcript_segments') return Promise.resolve([]);
    if (cmd === 'get_transcript_segments_since') return Promise.resolve([]);
    return Promise.resolve(undefined);
  }),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((event: string, handler: (e: { payload: unknown }) => void) => {
    const list = listenHandlers.get(event) ?? [];
    list.push(handler);
    listenHandlers.set(event, list);
    return Promise.resolve(() => {
      const idx = list.indexOf(handler);
      if (idx >= 0) list.splice(idx, 1);
    });
  }),
}));

vi.mock('../lib/tauriRuntime.js', () => ({
  isTauriRuntime: () => true,
}));

import { useTranscriptFinals } from './useTranscript.js';

function Probe({ id }: { id: string }) {
  useTranscriptFinals(id, { isActive: true });
  return <div data-meeting={id} />;
}

async function flush() {
  await act(async () => {
    await new Promise<void>((r) => setTimeout(r, 0));
  });
}

function countDeltaPolls(meetingId: string): number {
  return invokeCalls.filter(
    (c) => c.cmd === 'get_transcript_segments_since' && (c.args?.meeting_id as string) === meetingId
  ).length;
}

function countSnapshotFetches(meetingId: string): number {
  return invokeCalls.filter(
    (c) => c.cmd === 'get_transcript_segments' && (c.args?.meeting_id as string) === meetingId
  ).length;
}

function fire(event: string, meetingId: string) {
  for (const handler of listenHandlers.get(event) ?? []) {
    handler({ payload: meetingId });
  }
}

describe('useTranscript speaker-heal live bypass', () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    invokeCalls.length = 0;
    listenHandlers.clear();
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
  });

  afterEach(async () => {
    await act(async () => {
      root.unmount();
    });
    container.remove();
    await new Promise<void>((r) => setTimeout(r, 10));
  });

  it('does not poll on routine speaker-updated while live (activeRefcount > 0)', async () => {
    await act(async () => {
      root.render(<Probe id="m-heal-1" />);
    });
    await flush();
    const before = countDeltaPolls('m-heal-1');

    await act(async () => {
      fire('speaker-updated', 'm-heal-1');
    });
    await flush();

    expect(countDeltaPolls('m-heal-1')).toBe(before);
  });

  it('refreshes the live snapshot on speaker-heal, even while live', async () => {
    await act(async () => {
      root.render(<Probe id="m-heal-2" />);
    });
    await flush();
    const beforeSnapshots = countSnapshotFetches('m-heal-2');
    const beforeDeltas = countDeltaPolls('m-heal-2');

    await act(async () => {
      fire('speaker-heal', 'm-heal-2');
    });
    await flush();

    expect(countSnapshotFetches('m-heal-2')).toBeGreaterThan(beforeSnapshots);
    expect(countDeltaPolls('m-heal-2')).toBe(beforeDeltas);
  });

  it('ignores speaker-heal events for a different meeting', async () => {
    await act(async () => {
      root.render(<Probe id="m-heal-3" />);
    });
    await flush();
    const before = countDeltaPolls('m-heal-3');

    await act(async () => {
      fire('speaker-heal', 'some-other-meeting');
    });
    await flush();

    expect(countDeltaPolls('m-heal-3')).toBe(before);
  });
});
