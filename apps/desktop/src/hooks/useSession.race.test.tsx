// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useSession } from './useSessions.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

// Per-id deferred so the test controls get_meeting resolution ORDER (the race).
const deferreds = new Map<string, { resolve: (v: unknown) => void; promise: Promise<unknown> }>();
function deferredFor(id: string) {
  let resolve!: (v: unknown) => void;
  const promise = new Promise<unknown>((r) => {
    resolve = r;
  });
  const d = { resolve, promise };
  deferreds.set(id, d);
  return d;
}

// This unit runs in an idle browser test, not a Tauri webview. Keep the
// event bridge asynchronous and preserve listener registration/cleanup.
const eventCallbacks = vi.hoisted(() => new Set<(event: { payload: unknown }) => void>());
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (_name: string, callback: (event: { payload: unknown }) => void) => {
    eventCallbacks.add(callback);
    return () => {
      eventCallbacks.delete(callback);
    };
  }),
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: { id?: string }) => {
    if (cmd === 'get_meeting' && args?.id) return deferredFor(args.id).promise;
    return Promise.resolve(null);
  }),
}));

vi.mock('./useRecording.js', () => ({
  useRecordingStable: () => ({ meetingId: null, status: 'idle' }),
}));

let api: ReturnType<typeof useSession> | null = null;
function Harness({ id }: { id?: string }) {
  api = useSession(id);
  return null;
}

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  deferreds.clear();
  api = null;
  container = document.createElement('div');
  root = createRoot(container);
});

afterEach(() => {
  act(() => root.unmount());
  expect(eventCallbacks.size).toBe(0);
  vi.clearAllMocks();
});

async function flush() {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
}

describe('useSession stale-resolution guard', () => {
  it('a slow resolution for the PREVIOUS session must not overwrite the current one', async () => {
    await act(async () => {
      root.render(<Harness id="A" />);
    });
    await flush();

    // Switch to B before A resolves (fast A→B navigation).
    await act(async () => {
      root.render(<Harness id="B" />);
    });
    await flush();

    // B resolves first, then A resolves LATE.
    await act(async () => {
      deferreds.get('B')?.resolve({ id: 'B', title: 'Session B' });
    });
    await flush();
    await act(async () => {
      deferreds.get('A')?.resolve({ id: 'A', title: 'Session A' });
    });
    await flush();

    // The header must show B (the current session), not the late A.
    expect((api?.session as { id?: string } | null)?.id).toBe('B');
    expect(api?.loading).toBe(false);
  });
});
