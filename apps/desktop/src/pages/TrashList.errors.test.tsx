// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { describeUnknownError } from '../lib/userFacingError.js';
import { TrashList } from './TrashList.js';
const mocks = vi.hoisted(() => ({ useTrashedSessions: vi.fn(), reload: vi.fn() }));
vi.mock('../hooks/useSessions.js', () => ({
  useTrashedSessions: mocks.useTrashedSessions,
  formatDuration: () => '1m',
  formatSessionDate: () => 'Today',
}));
vi.mock('react-router-dom', () => ({ useNavigate: () => vi.fn() }));
(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let root: Root;
let host: HTMLDivElement;
beforeEach(() => {
  mocks.reload.mockClear();
  host = document.createElement('div');
  root = createRoot(host);
});
afterEach(() => act(() => root.unmount()));
it('does not claim Trash is empty after a failed load and keeps retry available', () => {
  mocks.useTrashedSessions.mockReturnValue({
    sessions: [],
    loading: false,
    reload: mocks.reload,
    loadError: describeUnknownError(new Error('database unavailable'), {
      command: 'list_trashed_meetings',
    }),
  });
  act(() => root.render(<TrashList />));
  expect(host.textContent).toContain('Could not load Trash');
  expect(host.textContent).not.toContain('Trash is empty');
  act(() =>
    [...host.querySelectorAll('button')]
      .find((button) => button.textContent === 'Retry loading Trash')
      ?.click()
  );
  expect(mocks.reload).toHaveBeenCalledOnce();
});
it('still shows the empty state after a successful empty response', () => {
  mocks.useTrashedSessions.mockReturnValue({
    sessions: [],
    loading: false,
    reload: mocks.reload,
    loadError: null,
  });
  act(() => root.render(<TrashList />));
  expect(host.textContent).toContain('Trash is empty');
  expect(host.querySelector('[role="alert"]')).toBeNull();
});
