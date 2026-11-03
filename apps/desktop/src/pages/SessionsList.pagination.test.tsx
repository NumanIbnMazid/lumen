// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { SessionsFilter } from '../hooks/useSessions.js';
import { describeUnknownError } from '../lib/userFacingError.js';
import { SessionsList } from './SessionsList.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const useSessionsMock = vi.hoisted(() => vi.fn());

vi.mock('../hooks/useSessions.js', () => ({
  useSessions: useSessionsMock,
  formatDuration: () => '1m',
  formatSessionDate: () => 'Today',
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

function row(page: number) {
  return {
    id: `meeting-page-${page}`,
    title: `Meeting page ${page}`,
    status: 'done',
    createdAt: 10_000 - page,
    startedAt: 10_000 - page,
    endedAt: 11_000 - page,
    durationMs: 1_000,
    segmentCount: 1,
  };
}

let container: HTMLDivElement | null = null;
let root: Root | null = null;

function changeInput(input: HTMLInputElement, value: string) {
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
  setter?.call(input, value);
  input.dispatchEvent(new Event('input', { bubbles: true }));
}

beforeEach(() => {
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
  useSessionsMock.mockReset();
  useSessionsMock.mockImplementation((filter: SessionsFilter) => {
    const page = filter.page ?? 1;
    return {
      sessions: [row(page)],
      totalCount: 10_000,
      unfilteredTotalCount: 10_000,
      availableLanguages: ['en', 'fr'],
      page,
      pageSize: filter.pageSize ?? 7,
      loading: false,
      activeMeetingId: null,
      reload: vi.fn(),
    };
  });
});

afterEach(() => {
  act(() => root?.unmount());
  container?.remove();
  root = null;
  container = null;
  vi.clearAllMocks();
});

describe('SessionsList server pagination', () => {
  it('renders only the returned page and asks the server for the next page', () => {
    act(() => root?.render(<SessionsList />));
    expect(container?.textContent).toContain('Meeting page 1');
    expect(container?.textContent).not.toContain('Meeting page 2');
    expect(container?.textContent).toContain('10000 meetings');

    const next = container?.querySelector<HTMLButtonElement>('button[aria-label="Next page"]');
    act(() => next?.click());

    const latest = useSessionsMock.mock.calls.at(-1)?.[0] as SessionsFilter;
    expect(latest).toMatchObject({ page: 2, pageSize: 7, sort: 'newest' });
    expect(container?.textContent).toContain('Meeting page 2');
    expect(container?.querySelectorAll('button[aria-label^="Open recording"]')).toHaveLength(1);
  });

  it('mirrors the native scalar query and title limits for astral text', () => {
    act(() => root?.render(<SessionsList />));

    const search = container?.querySelector<HTMLInputElement>('input[placeholder^="Search title"]');
    act(() => {
      if (!search) return;
      changeInput(search, '𝄞'.repeat(257));
    });
    expect(Array.from(search?.value ?? '')).toHaveLength(256);

    const rename = container?.querySelector<HTMLButtonElement>('button[title="Rename"]');
    act(() => rename?.click());
    const renameInput = container?.querySelector<HTMLInputElement>('input.pointer-events-auto');
    act(() => {
      if (!renameInput) return;
      changeInput(renameInput, '😀'.repeat(161));
    });
    expect(Array.from(renameInput?.value ?? '')).toHaveLength(160);
  });
});

it('shows a retryable load failure instead of the empty-recordings state', async () => {
  const reload = vi.fn();
  useSessionsMock.mockReturnValue({
    sessions: [],
    totalCount: 0,
    unfilteredTotalCount: 0,
    availableLanguages: [],
    page: 1,
    pageSize: 7,
    loading: false,
    activeMeetingId: null,
    reload,
    loadError: describeUnknownError(new Error('database unavailable'), {
      command: 'search_meetings_page',
    }),
  });
  await act(async () => root?.render(<SessionsList />));
  expect(container?.textContent).toContain('Could not load recordings');
  expect(container?.textContent).not.toContain('No recordings yet');
  expect(container?.textContent).toContain('Recording count unavailable');
  expect(container?.textContent).not.toContain('0 meetings');
  const retry = [...(container?.querySelectorAll('button') ?? [])].find(
    (button) => button.textContent === 'Retry loading recordings'
  );
  act(() => retry?.click());
  expect(reload).toHaveBeenCalledOnce();
});
