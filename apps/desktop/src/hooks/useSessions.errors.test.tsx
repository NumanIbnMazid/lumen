// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { type SessionRow, useSession, useSessions, useTrashedSessions } from './useSessions.js';
const mocks = vi.hoisted(() => ({ invoke: vi.fn(), log: vi.fn(async () => {}) }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => {} }));
vi.mock('@tauri-apps/plugin-log', () => ({ error: mocks.log }));
vi.mock('./useRecording.js', () => ({
  useRecordingStable: () => ({ meetingId: null, status: 'idle' }),
}));
(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let root: Root;
let list: ReturnType<typeof useSessions>;
let trash: ReturnType<typeof useTrashedSessions>;
let detail: ReturnType<typeof useSession>;
const row = { id: 'synthetic-recording', status: 'done', recordingStatus: 'done' } as SessionRow;
const PRIVATE = 'SYNTHETIC_PRIVATE_FAILURE';
function Probe({ id = row.id }: { id?: string }) {
  list = useSessions();
  trash = useTrashedSessions();
  detail = useSession(id);
  return null;
}
beforeEach(() => {
  mocks.invoke.mockReset();
  mocks.log.mockClear();
  root = createRoot(document.createElement('div'));
});
afterEach(() => act(() => root.unmount()));
async function reloadAll() {
  await act(async () => {
    await Promise.all([list.reload(), trash.reload(), detail.reload()]);
  });
}
function succeed(command: string) {
  return Promise.resolve(
    command === 'get_meeting'
      ? row
      : command === 'list_trashed_meetings'
        ? [row]
        : {
            items: [row],
            total: 1,
            unfilteredTotal: 1,
            availableLanguages: [],
            page: 1,
            pageSize: 20,
          }
  );
}
it('distinguishes failed cold reads from missing/empty data and clears errors after retry', async () => {
  mocks.invoke.mockRejectedValue(new Error(`database unavailable ${PRIVATE}`));
  await act(async () => root.render(<Probe />));
  for (const state of [list, trash, detail]) {
    expect(state.loading).toBe(false);
    expect(state.loadError?.code).toBe('DATABASE_ERROR');
    expect(state.loadError?.copyReportText).not.toContain(PRIVATE);
  }
  expect(mocks.log).toHaveBeenCalledTimes(3);
  mocks.invoke.mockImplementation(succeed);
  await reloadAll();
  expect(list.sessions).toEqual([row]);
  expect(trash.sessions).toEqual([row]);
  expect(detail.session).toEqual(row);
  for (const state of [list, trash, detail]) expect(state.loadError).toBeNull();
});
it('retains visible recordings, Trash and detail when a background refresh fails', async () => {
  mocks.invoke.mockImplementation(succeed);
  await act(async () => root.render(<Probe />));
  mocks.invoke.mockRejectedValue(new Error(PRIVATE));
  await reloadAll();
  expect(list.sessions).toEqual([row]);
  expect(list.totalCount).toBe(1);
  expect(trash.sessions).toEqual([row]);
  expect(detail.session).toEqual(row);
  for (const state of [list, trash, detail]) expect(state.loadError).not.toBeNull();
});
it('does not display an error for an older detail request after navigating to another recording', async () => {
  let rejectOld!: (reason: unknown) => void;
  mocks.invoke.mockImplementation((cmd: string, args?: { id?: string }) => {
    if (cmd === 'get_meeting' && args?.id === row.id)
      return new Promise((_resolve, reject) => {
        rejectOld = reject;
      });
    if (cmd === 'get_meeting') return Promise.resolve({ ...row, id: 'new-recording' });
    return succeed(cmd);
  });
  await act(async () => root.render(<Probe />));
  await act(async () => root.render(<Probe id="new-recording" />));
  await act(async () => rejectOld(new Error(PRIVATE)));
  expect(detail.session?.id).toBe('new-recording');
  expect(detail.loadError).toBeNull();
  expect(mocks.log).not.toHaveBeenCalled();
});
