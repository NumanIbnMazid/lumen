// @vitest-environment happy-dom
/**
 * LUM-0191 — a heal must not reconcile the whole transcript.
 *
 * `speaker-heal` refetches the full transcript because a repair can land behind
 * the incremental cursor. That refetch used to hand back a fresh object for
 * every row, so one corrected speaker made every caption row in the meeting
 * re-render while the user was reading it. Rows the snapshot did not change must
 * come back as the same objects.
 */
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

interface Row {
  id: string;
  meeting_id: string;
  start_ms: number;
  end_ms: number;
  text: string;
  language: string | null;
  speaker_id: string | null;
  created_at: number;
}

const MEETING = 'meeting-snapshot-identity';

function row(id: string, startMs: number, speakerId: string | null): Row {
  return {
    id,
    meeting_id: MEETING,
    start_ms: startMs,
    end_ms: startMs + 1_000,
    text: `line ${id}`,
    language: 'en',
    speaker_id: speakerId,
    created_at: startMs,
  };
}

let snapshotRows: Row[] = [];
const listenHandlers = new Map<string, ((event: { payload: unknown }) => void)[]>();

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string) => {
    if (cmd === 'get_transcript_segments') return Promise.resolve(snapshotRows);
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

import { type TranscriptSegment, useTranscriptFinals } from './useTranscript.js';

let observed: TranscriptSegment[] = [];

function Probe() {
  observed = useTranscriptFinals(MEETING, { isActive: true });
  return null;
}

async function emit(event: string, payload: unknown): Promise<void> {
  for (const handler of listenHandlers.get(event) ?? []) handler({ payload });
  await act(async () => {
    await Promise.resolve();
  });
}

describe('a heal refetch preserves unchanged row identity (LUM-0191)', () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    listenHandlers.clear();
    snapshotRows = [row('a', 0, 'sp1'), row('b', 2_000, 'sp1'), row('c', 4_000, 'sp1')];
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
  });

  afterEach(() => {
    act(() => root.unmount());
    container.remove();
  });

  it('returns the same objects for rows the heal did not touch', async () => {
    await act(async () => {
      root.render(<Probe />);
      await Promise.resolve();
    });
    await act(async () => {
      await Promise.resolve();
    });

    expect(observed).toHaveLength(3);
    const before = observed;

    // The engine repairs row `b`'s speaker and re-emits the whole transcript.
    snapshotRows = [row('a', 0, 'sp1'), row('b', 2_000, 'sp2'), row('c', 4_000, 'sp1')];
    await emit('speaker-heal', MEETING);
    await act(async () => {
      await Promise.resolve();
    });

    expect(observed).not.toBe(before);
    expect(observed[0]).toBe(before[0]);
    expect(observed[2]).toBe(before[2]);
    expect(observed[1]).not.toBe(before[1]);
    expect(observed[1]?.speaker_id).toBe('sp2');
  });

  it('keeps the array itself when nothing changed', async () => {
    await act(async () => {
      root.render(<Probe />);
      await Promise.resolve();
    });
    await act(async () => {
      await Promise.resolve();
    });
    const before = observed;

    await emit('speaker-heal', MEETING);
    await act(async () => {
      await Promise.resolve();
    });

    expect(observed).toBe(before);
  });
});
