// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { SessionsList } from './SessionsList.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

// The sibling pagination test mocks `useSessions` so the resolved page equals the
// requested page in the very same render. A real fetch cannot do that: the server
// page trails the requested page until the round trip lands. These tests drive the
// real hook over a controllable `invoke` so that gap is present, because the gap is
// where page navigation used to die.
type Deferred = { resolve: (value: unknown) => void };
const requests: Array<{ command: string; args: Record<string, unknown>; deferred: Deferred }> = [];

/**
 * The page is not the only thing on screen that calls `invoke` — the folder and
 * tag filters load their own lists (LUM-0258). These tests are about paging, so
 * they look only at the page query rather than at whatever happened to be last.
 */
const pageRequests = () => requests.filter((r) => r.command === 'search_meetings_page');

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
  invoke: vi.fn((command: string, args: Record<string, unknown>) => {
    // The organisation lists resolve immediately and empty: they are not what
    // these tests are measuring, and leaving them pending would hang the render.
    if (command === 'list_folders' || command === 'list_tags') return Promise.resolve([]);
    let resolve!: (value: unknown) => void;
    const promise = new Promise<unknown>((done) => {
      resolve = done;
    });
    requests.push({ command, args, deferred: { resolve } });
    return promise;
  }),
}));

vi.mock('../hooks/useRecording.js', () => ({
  useRecordingStable: () => ({ meetingId: null, status: 'idle' }),
}));
vi.mock('../hooks/useSupabaseAuth.js', () => ({ useSupabaseAuth: () => ({ signedIn: false }) }));
vi.mock('../hooks/useUnresolvedSyncConflicts.js', () => ({
  useUnresolvedSyncConflicts: () => ({ meetingIds: new Set<string>() }),
}));
vi.mock('../lib/invokeWithFeedback.js', () => ({
  invokeWithFeedback: vi.fn(async () => ({ ok: true, data: undefined })),
}));
vi.mock('react-router-dom', () => ({ useNavigate: () => vi.fn() }));
vi.mock('react-datepicker', () => ({ default: () => null }));

const PAGE_SIZE = 7;
/** Mutable so a test can shrink the library underneath the reader. */
let TOTAL = 70;

function response(page: number) {
  return {
    items: [
      {
        id: `meeting-page-${page}`,
        title: `Meeting page ${page}`,
        status: 'done',
        createdAt: 10_000 - page,
        startedAt: 10_000 - page,
        endedAt: 11_000 - page,
        durationMs: 1_000,
        segmentCount: 1,
      },
    ],
    total: TOTAL,
    unfilteredTotal: TOTAL,
    availableLanguages: ['en'],
    page,
    pageSize: PAGE_SIZE,
  };
}

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  requests.length = 0;
  TOTAL = 70;
  const values = new Map<string, string>();
  Object.defineProperty(globalThis, 'localStorage', {
    configurable: true,
    value: {
      getItem: (key: string) => values.get(key) ?? null,
      setItem: (key: string, value: string) => values.set(key, value),
      clear: () => values.clear(),
    },
  });
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root.unmount());
  expect(eventCallbacks.size).toBe(0);
  container.remove();
  vi.clearAllMocks();
});

async function flush() {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
}

/** Settle the newest in-flight request with the page it actually asked for. */
async function settleLatest() {
  const latest = pageRequests().at(-1);
  const page = Number(latest?.args.page ?? 1);
  await act(async () => latest?.deferred.resolve(response(page)));
  await flush();
}

function click(selector: string) {
  const button = container.querySelector<HTMLButtonElement>(selector);
  expect(button, `expected to find ${selector}`).toBeTruthy();
  act(() => button?.click());
}

function clickPageNumber(page: number) {
  const nav = container.querySelector('nav[aria-label="Sessions pagination"]');
  const button = Array.from(nav?.querySelectorAll('button') ?? []).find(
    (candidate) => candidate.textContent?.trim() === String(page)
  );
  expect(button, `expected a button for page ${page}`).toBeTruthy();
  act(() => button?.click());
}

function requestedPages() {
  return pageRequests().map((request) => Number(request.args.page ?? 1));
}

describe('SessionsList page navigation against a fetch that trails the click', () => {
  it('moves to the next page and stays there', async () => {
    await act(async () => root.render(<SessionsList />));
    await settleLatest();
    expect(container.textContent).toContain('Meeting page 1');

    click('button[aria-label="Next page"]');
    await flush();

    // The click must survive the render where the hook still reports page 1.
    expect(requestedPages().at(-1)).toBe(2);

    await settleLatest();
    expect(container.textContent).toContain('Meeting page 2');
    expect(container.textContent).not.toContain('Meeting page 1');

    // And it must not quietly re-request page 1 afterwards.
    await flush();
    expect(requestedPages().at(-1)).toBe(2);
  });

  it('walks forward across several pages without snapping back', async () => {
    await act(async () => root.render(<SessionsList />));
    await settleLatest();

    for (const expected of [2, 3, 4]) {
      click('button[aria-label="Next page"]');
      await flush();
      await settleLatest();
      expect(container.textContent).toContain(`Meeting page ${expected}`);
    }
  });

  it('jumps straight to a numbered page', async () => {
    await act(async () => root.render(<SessionsList />));
    await settleLatest();

    clickPageNumber(5);
    await flush();
    await settleLatest();

    expect(container.textContent).toContain('Meeting page 5');
  });

  it('goes back to the previous page', async () => {
    await act(async () => root.render(<SessionsList />));
    await settleLatest();

    click('button[aria-label="Next page"]');
    await flush();
    await settleLatest();
    expect(container.textContent).toContain('Meeting page 2');

    click('button[aria-label="Previous page"]');
    await flush();
    await settleLatest();

    expect(container.textContent).toContain('Meeting page 1');
    expect(requestedPages().at(-1)).toBe(1);
  });

  // The clamp this fix narrowed still has a job: a reader parked past the end of
  // a shrunken library must be pulled back to the last page that exists.
  it('pulls the reader back when their page no longer exists', async () => {
    await act(async () => root.render(<SessionsList />));
    await settleLatest();

    clickPageNumber(10);
    await flush();
    await settleLatest();
    expect(container.textContent).toContain('Page 10 of 10');

    // The library shrinks to three pages while the reader sits on page 10.
    TOTAL = 21;
    click('button[title="Move to Trash"]');
    await flush();
    const confirm = Array.from(document.querySelectorAll('button')).find(
      (button) => button.textContent?.trim() === 'Move to Trash'
    );
    expect(confirm, 'expected the confirm button').toBeTruthy();
    await act(async () => confirm?.click());
    await flush();
    await settleLatest();
    await flush();

    expect(requestedPages().at(-1)).toBe(3);

    await settleLatest();
    expect(container.textContent).toContain('Page 3 of 3');
    expect(container.textContent).toContain('Meeting page 3');
  });
});
