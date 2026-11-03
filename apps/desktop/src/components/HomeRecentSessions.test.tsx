// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { SessionsFilter } from '../hooks/useSessions.js';
import { describeUnknownError } from '../lib/userFacingError.js';
import { RecentSessions } from '../pages/Home.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const useSessionsMock = vi.hoisted(() => vi.fn());

vi.mock('../hooks/useSessions.js', () => ({
  useSessions: useSessionsMock,
  formatDuration: () => '1m',
  formatSessionDate: () => 'Today',
}));

vi.mock('react-router-dom', () => ({ useNavigate: () => vi.fn() }));

vi.mock('../hooks/useRecording.js', () => ({
  useRecording: () => ({ status: 'idle', elapsedMs: 0, meetingId: null, start: vi.fn() }),
  useRecordingStable: () => ({ error: null, dismissError: vi.fn() }),
}));

vi.mock('../hooks/useVoiceLibrary.js', () => ({
  useVoiceLibraryProfiles: () => [],
}));

function row(index: number) {
  return {
    id: `meeting-${index}`,
    title: `Meeting ${index}`,
    status: 'done',
    createdAt: 1_000 - index,
    startedAt: 1_000 - index,
    endedAt: 2_000 - index,
    durationMs: 1_000,
    segmentCount: 1,
  };
}

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
  useSessionsMock.mockReset();
  useSessionsMock.mockReturnValue({
    sessions: [row(1), row(2), row(3), row(4), row(5)],
    totalCount: 10_000,
    loading: false,
  });
});

afterEach(() => {
  act(() => root.unmount());
  container.remove();
  vi.clearAllMocks();
});

describe('Home recent sessions', () => {
  it('requests only the five newest rows instead of the entire history', () => {
    act(() => root.render(<RecentSessions onNavigate={() => {}} />));

    const filter = useSessionsMock.mock.calls[0]?.[0] as SessionsFilter;
    expect(filter).toEqual({ page: 1, pageSize: 5, sort: 'newest' });
    const meetingButtons = Array.from(container.querySelectorAll('button')).filter((button) =>
      button.textContent?.includes('Meeting ')
    );
    expect(meetingButtons).toHaveLength(5);
    expect(container.textContent).toContain('View all');
  });
});

it('shows a load failure and retry rather than the first-recording prompt', () => {
  const reload = vi.fn();
  useSessionsMock.mockReturnValue({
    sessions: [],
    totalCount: 0,
    loading: false,
    reload,
    loadError: describeUnknownError(new Error('database unavailable'), {
      command: 'search_meetings_page',
    }),
  });
  act(() => root.render(<RecentSessions onNavigate={() => {}} />));
  expect(container.textContent).toContain('Could not load recent recordings');
  expect(container.textContent).not.toContain('Your recordings will appear here');
  act(() =>
    [...container.querySelectorAll('button')]
      .find((button) => button.textContent === 'Retry loading recordings')
      ?.click()
  );
  expect(reload).toHaveBeenCalledOnce();
});
