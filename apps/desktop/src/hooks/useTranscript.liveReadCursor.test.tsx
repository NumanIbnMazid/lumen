// @vitest-environment happy-dom
/**
 * LUM-0295: while a recording is live, the engine names rows that are already
 * on screen, usually after newer finals have arrived. The live poll used to
 * read from the newest cursor the store had seen, which those newer finals had
 * already lifted past the change, so the name stayed invisible until an
 * unrelated full refresh (measured: 25 s for the first names of a meeting).
 */
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

interface Row {
  id: string;
  meeting_id: string;
  start_ms: number;
  end_ms: number;
  text: string;
  language: string;
  speaker_id: string | null;
  speaker_updated_at: number | null;
  speaker_update_reason: string | null;
  turn_key: string;
  created_at: number;
}

/** The live buffer as the backend holds it. */
const backend: Row[] = [];
const sinceCursors: number[] = [];
const listenHandlers = new Map<string, ((event: { payload: unknown }) => void)[]>();

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: Record<string, unknown>) => {
    if (cmd === 'get_transcript_segments')
      return Promise.resolve(backend.map((row) => ({ ...row })));
    if (cmd === 'get_transcript_segments_since') {
      const cursor = Number(args?.cursor_ms ?? 0);
      sinceCursors.push(cursor);
      // The live buffer's own filter (`snapshot_segments_since`).
      return Promise.resolve(
        backend
          .filter(
            (row) =>
              row.created_at > cursor ||
              (row.speaker_updated_at !== null && row.speaker_updated_at > cursor)
          )
          .map((row) => ({ ...row }))
      );
    }
    return Promise.resolve(undefined);
  }),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((event: string, handler: (e: { payload: unknown }) => void) => {
    const list = listenHandlers.get(event) ?? [];
    list.push(handler);
    listenHandlers.set(event, list);
    return Promise.resolve(() => {
      const index = list.indexOf(handler);
      if (index >= 0) list.splice(index, 1);
    });
  }),
}));

vi.mock('../lib/tauriRuntime.js', () => ({ isTauriRuntime: () => true }));

import { useTranscriptFinals } from './useTranscript.js';

function row(index: number, createdAt: number): Row {
  return {
    id: `live-row-${index}`,
    meeting_id: 'live-read-meeting',
    start_ms: index * 1_000,
    end_ms: index * 1_000 + 800,
    text: `Synthetic line ${index}.`,
    language: 'en',
    speaker_id: null,
    speaker_updated_at: null,
    speaker_update_reason: null,
    turn_key: `turn-${index.toString(16).padStart(32, '0')}`,
    created_at: createdAt,
  };
}

function Probe({ live }: { live: boolean }) {
  const finals = useTranscriptFinals('live-read-meeting', { isActive: live });
  return (
    <div>
      {finals.map((segment) => (
        <p key={segment.id} data-row-id={segment.id} data-speaker={segment.speaker_id ?? 'none'} />
      ))}
    </div>
  );
}

function fire(event: string, payload: unknown) {
  for (const handler of listenHandlers.get(event) ?? []) handler({ payload });
}

async function flush(ms = 0) {
  await act(async () => {
    await new Promise<void>((resolve) => setTimeout(resolve, ms));
  });
}

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  backend.length = 0;
  sinceCursors.length = 0;
  listenHandlers.clear();
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root.unmount());
  container.remove();
});

function speakerOf(id: string): string | null | undefined {
  return container.querySelector<HTMLElement>(`[data-row-id="${id}"]`)?.dataset.speaker;
}

async function attributeAfterANewerFinal(): Promise<void> {
  // A first line is on screen, still waiting for its speaker.
  backend.push(row(1, 1_000));
  await flush(20);
  expect(speakerOf('live-row-1')).toBe('none');
  // A newer final arrives through the event channel…
  const newer = row(2, 3_000);
  backend.push(newer);
  act(() => fire('transcript-segment', { ...newer }));
  expect(speakerOf('live-row-2')).toBe('none');
  // …and the engine then names the first line, stamped a moment *before* that
  // final's creation time, as the forward-only clock allows.
  const first = backend[0];
  if (!first) throw new Error('missing first row');
  first.speaker_id = 'cluster-a';
  first.speaker_updated_at = 2_500;
  first.speaker_update_reason = 'local_row_attribution';
}

it('shows a live name the engine gave a line after newer lines arrived', async () => {
  act(() => root.render(<Probe live />));
  await attributeAfterANewerFinal();
  // One live poll interval (400 ms), with nothing else happening.
  await flush(500);

  expect(speakerOf('live-row-1')).toBe('cluster-a');
  // Read from just below the last completed read, not from the newest final.
  expect(Math.min(...sinceCursors)).toBeLessThan(2_500);
});

it('keeps the saved-transcript poll on the newest cursor', async () => {
  act(() => root.render(<Probe live={false} />));
  backend.push(row(1, 1_000));
  await flush(20);
  const saved = row(2, 3_000);
  backend.push(saved);
  act(() => fire('transcript-segment', { ...saved }));
  await flush(5_200);

  expect(sinceCursors.length).toBeGreaterThan(0);
  expect(sinceCursors.every((cursor) => cursor >= 1_000)).toBe(true);
}, 10_000);

it('starts the live poll when a window built hidden is shown (the recording window)', async () => {
  let visibility: DocumentVisibilityState = 'hidden';
  const descriptor = Object.getOwnPropertyDescriptor(Document.prototype, 'visibilityState');
  Object.defineProperty(document, 'visibilityState', {
    configurable: true,
    get: () => visibility,
  });
  try {
    backend.push(row(1, 1_000));
    act(() => root.render(<Probe live />));
    await flush(20);
    const first = backend[0];
    if (!first) throw new Error('missing first row');
    first.speaker_id = 'cluster-a';
    first.speaker_updated_at = 1_500;
    first.speaker_update_reason = 'local_row_attribution';
    await flush(500);
    // Hidden: no poll ran, so the name is not on screen yet.
    expect(sinceCursors).toHaveLength(0);

    visibility = 'visible';
    act(() => {
      document.dispatchEvent(new Event('visibilitychange'));
    });
    await flush(500);

    expect(sinceCursors.length).toBeGreaterThan(0);
    expect(speakerOf('live-row-1')).toBe('cluster-a');
  } finally {
    // biome-ignore lint/performance/noDelete: restore the prototype getter
    delete (document as unknown as Record<string, unknown>).visibilityState;
    if (descriptor) Object.defineProperty(Document.prototype, 'visibilityState', descriptor);
  }
});
