// @vitest-environment happy-dom
/**
 * LUM-0295: while a recording is live, the engine names rows that are already
 * on screen. It stamps the name just before it takes the transcript's write
 * lock, while a new row is stamped inside it, so a live poll can return a newer
 * row before a name stamped earlier lands — and a poll that reads from the
 * newest cursor then skips that name until an unrelated full refresh. The
 * recording window is also built hidden, and its live poll must start once it
 * is shown (measured in the real app: first names waited 25 s).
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

/** Each test reads its own meeting, so no test inherits another's store. */
let meetingId = 'live-read-meeting-0';
let seq = 0;
/** The live buffer as the backend holds it. */
const backend: Row[] = [];
const sinceCursors: number[] = [];
const listenHandlers = new Map<string, ((event: { payload: unknown }) => void)[]>();

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: Record<string, unknown>) => {
    if (cmd === 'get_transcript_segments')
      return Promise.resolve(backend.map((row) => ({ ...row })));
    if (cmd === 'get_transcript_segments_since') {
      if (args?.meeting_id !== meetingId) return Promise.resolve([]);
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
    id: `${meetingId}-row-${index}`,
    meeting_id: meetingId,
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

/** What `transcript-segment` really carries: no `created_at`, no speaker stamp. */
function shipped(r: Row) {
  const { created_at: _c, speaker_updated_at: _u, speaker_update_reason: _r, ...rest } = r;
  return rest;
}

function Probe({ live }: { live: boolean }) {
  const finals = useTranscriptFinals(meetingId, { isActive: live });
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
  seq += 1;
  meetingId = `live-read-meeting-${seq}`;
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

function speakerOf(index: number): string | null | undefined {
  return container.querySelector<HTMLElement>(`[data-row-id="${meetingId}-row-${index}"]`)?.dataset
    .speaker;
}

function name(index: number, stampMs: number) {
  const target = backend.find((r) => r.id === `${meetingId}-row-${index}`);
  if (!target) throw new Error(`missing row ${index}`);
  target.speaker_id = 'cluster-a';
  target.speaker_updated_at = stampMs;
  target.speaker_update_reason = 'local_row_attribution';
}

it('shows a name stamped just before a newer row that a poll already returned', async () => {
  backend.push(row(1, 1_000));
  act(() => root.render(<Probe live />));
  await flush(20);
  expect(speakerOf(1)).toBe('none');

  const newer = row(2, 3_000);
  backend.push(newer);
  act(() => fire('transcript-segment', shipped(newer)));
  await flush(500); // a live poll completes and returns the newer row
  expect(sinceCursors.length).toBeGreaterThan(0);

  // The engine stamped the first row's name before the newer row was written.
  name(1, 2_500);
  await flush(500);

  expect(speakerOf(1)).toBe('cluster-a');
});

it('a saved transcript polls from exactly the newest cursor it has read', async () => {
  backend.push(row(1, 1_000), row(2, 3_000));
  act(() => root.render(<Probe live={false} />));
  await flush(5_200);

  expect(sinceCursors).toEqual([3_000]);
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
    name(1, 1_500);
    await flush(500);
    // Hidden: no poll ran, so the name is not on screen yet.
    expect(sinceCursors).toHaveLength(0);
    expect(speakerOf(1)).toBe('none');

    visibility = 'visible';
    act(() => {
      document.dispatchEvent(new Event('visibilitychange'));
    });
    await flush(500);

    expect(sinceCursors.length).toBeGreaterThan(0);
    expect(speakerOf(1)).toBe('cluster-a');
  } finally {
    // biome-ignore lint/performance/noDelete: restore the prototype getter
    delete (document as unknown as Record<string, unknown>).visibilityState;
    if (descriptor) Object.defineProperty(Document.prototype, 'visibilityState', descriptor);
  }
});
