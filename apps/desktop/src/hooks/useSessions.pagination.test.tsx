// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useSessions } from './useSessions.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

type Deferred = { resolve: (value: unknown) => void; promise: Promise<unknown> };
const requests: Array<{ args: Record<string, unknown>; deferred: Deferred }> = [];
const recordingState = vi.hoisted(() => ({
  meetingId: null as string | null,
  status: 'recording',
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((_command: string, args: Record<string, unknown>) => {
    let resolve!: (value: unknown) => void;
    const promise = new Promise<unknown>((done) => {
      resolve = done;
    });
    requests.push({ args, deferred: { resolve, promise } });
    return promise;
  }),
}));

const events = vi.hoisted(() => new Map<string, () => void>());
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (name: string, callback: () => void) => {
    events.set(name, callback);
    return () => events.delete(name);
  }),
}));

vi.mock('./useRecording.js', () => ({
  useRecordingStable: () => recordingState,
}));

let api: ReturnType<typeof useSessions> | null = null;
function Harness({ page }: { page: number }) {
  api = useSessions({ page, pageSize: 7, language: 'en', sort: 'oldest' });
  return null;
}

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  requests.length = 0;
  api = null;
  recordingState.meetingId = null;
  recordingState.status = 'recording';
  container = document.createElement('div');
  root = createRoot(container);
});

afterEach(() => {
  act(() => root.unmount());
  vi.clearAllMocks();
});

async function flush() {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
}

function response(id: string, page: number) {
  return {
    items: [
      {
        id,
        title: id,
        status: 'done',
        createdAt: page,
        startedAt: page,
        endedAt: page + 1,
        durationMs: 1,
        segmentCount: 1,
      },
    ],
    total: 10_000,
    unfilteredTotal: 12_000,
    availableLanguages: ['en', 'fr'],
    page,
    pageSize: 7,
  };
}

describe('useSessions server pagination', () => {
  it('loads an ordinary idle mount exactly once', async () => {
    recordingState.status = 'idle';
    await act(async () => root.render(<Harness page={1} />));

    expect(requests).toHaveLength(1);
  });

  it('loads a mount opened during an active recording exactly once', async () => {
    recordingState.meetingId = 'active-meeting';
    recordingState.status = 'recording';
    await act(async () => root.render(<Harness page={1} />));

    expect(requests).toHaveLength(1);
  });

  it('refreshes once when a new active meeting starts after mount', async () => {
    recordingState.status = 'idle';
    await act(async () => root.render(<Harness page={1} />));
    expect(requests).toHaveLength(1);

    recordingState.status = 'recording';
    recordingState.meetingId = 'new-active-meeting';
    await act(async () => root.render(<Harness page={1} />));

    expect(requests).toHaveLength(2);
  });

  it('refreshes once when recording completes and not again on stopped to idle', async () => {
    await act(async () => root.render(<Harness page={1} />));
    expect(requests).toHaveLength(1);

    recordingState.status = 'stopped';
    await act(async () => root.render(<Harness page={1} />));
    recordingState.status = 'idle';
    await act(async () => root.render(<Harness page={1} />));

    expect(requests).toHaveLength(2);
  });

  it('sends bounded page/filter/sort arguments and exposes server metadata', async () => {
    await act(async () => root.render(<Harness page={3} />));
    expect(requests).toHaveLength(1);
    expect(requests[0]?.args).toMatchObject({
      language: 'en',
      sort: 'oldest',
      page: 3,
      page_size: 7,
    });

    await act(async () => requests[0]?.deferred.resolve(response('page-3', 3)));
    await flush();
    expect(api?.sessions.map((session) => session.id)).toEqual(['page-3']);
    expect(api?.totalCount).toBe(10_000);
    expect(api?.unfilteredTotalCount).toBe(12_000);
    expect(api?.availableLanguages).toEqual(['en', 'fr']);
    expect(api?.page).toBe(3);
  });

  it('cannot let a slow prior page overwrite the current page', async () => {
    await act(async () => root.render(<Harness page={1} />));
    await act(async () => root.render(<Harness page={2} />));
    expect(requests).toHaveLength(2);

    await act(async () => requests[1]?.deferred.resolve(response('page-2', 2)));
    await flush();
    await act(async () => requests[0]?.deferred.resolve(response('stale-page-1', 1)));
    await flush();

    expect(api?.sessions.map((session) => session.id)).toEqual(['page-2']);
    expect(api?.page).toBe(2);
    expect(api?.loading).toBe(false);
  });
});

it('refreshes saved duration when finalization lands after the initial Stop refresh', async () => {
  await act(async () => root.render(<Harness page={1} />));
  recordingState.status = 'stopped';
  await act(async () => root.render(<Harness page={1} />));
  expect(requests).toHaveLength(2);
  await act(async () => events.get('recording-finalized')?.());
  expect(requests).toHaveLength(3);
});
