// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { Simulate } from 'react-dom/test-utils';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { SessionDetail } from './SessionDetail.js';
const state = vi.hoisted(() => ({
  phase: 'recording',
  recording: {
    meetingId: 'test-a' as string | null,
    status: 'recording',
    elapsedMs: 3661000,
    liveCaptionsWarning: null,
  },
  addNote: vi.fn(async () => null),
  empty: [],
  reload: vi.fn(),
}));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(async () => null),
  convertFileSrc: (path: string) => path,
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('../hooks/useRecording.js', () => ({
  useRecording: () => state.recording,
  useRecordingStable: () => state.recording,
}));
vi.mock('../hooks/useSessions.js', () => ({
  useSession: () => ({
    session: {
      id: 'test-a',
      title: 'Synthetic session',
      status: 'recording',
      createdAt: 0,
      durationMs: null,
      segmentCount: 0,
    },
    loading: false,
    reload: state.reload,
    recordingPhase: state.phase,
    finalizationError: null,
  }),
  formatSessionDate: () => 'Today',
}));
vi.mock('../hooks/useSyncStatus.js', () => ({ useSyncStatus: () => null }));
vi.mock('../hooks/useTranscript.js', () => ({
  useTranscriptFinals: () => state.empty,
  useTranscript: () => ({ finalSegments: state.empty }),
}));
vi.mock('../hooks/useMargins.js', () => ({
  useMargins: () => ({
    notes: state.empty,
    loading: false,
    addNote: state.addNote,
    updateNote: vi.fn(),
    deleteNote: vi.fn(),
  }),
}));
vi.mock('../components/MeetingOrganisation.js', () => ({ MeetingOrganisation: () => null }));
vi.mock('../components/SyncConflictsBanner.js', () => ({ SyncConflictsBanner: () => null }));
vi.mock('../components/LiveTranscript.js', () => ({
  LiveTranscript: ({ recordingPhase = 'recording' }: { recordingPhase?: string }) => (
    <div data-testid="transcript-phase">{recordingPhase}</div>
  ),
}));
vi.mock('../components/AddSelectionToVocabulary.js', () => ({
  AddSelectionToVocabulary: () => null,
}));
(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let root: Root;
let container: HTMLDivElement;
async function render(tab = 'margins') {
  await act(async () =>
    root.render(
      <MemoryRouter initialEntries={[`/sessions/test-a/${tab}`]}>
        <Routes>
          <Route path="/sessions/:id/*" element={<SessionDetail />} />
        </Routes>
      </MemoryRouter>
    )
  );
}
async function saveNote() {
  const input = container.querySelector('textarea');
  if (!input) throw new Error('Notes input missing');
  await act(async () =>
    Simulate.change(input, { target: { value: 'Synthetic note' } } as unknown as Parameters<
      typeof Simulate.change
    >[1])
  );
  const button = [...container.querySelectorAll('button')].find(
    (node) => node.textContent === 'Save'
  );
  if (!button) throw new Error('Save missing');
  await act(async () => button.click());
}
beforeEach(() => {
  state.phase = 'recording';
  state.recording = {
    meetingId: 'test-a',
    status: 'recording',
    elapsedMs: 3661000,
    liveCaptionsWarning: null,
  };
  state.addNote.mockClear();
  container = document.createElement('div');
  root = createRoot(container);
});
afterEach(() => act(() => root.unmount()));
it('anchors active notes to their own recording position', async () => {
  await render();
  await saveNote();
  expect(state.addNote).toHaveBeenCalledWith('Synthetic note', 3661000);
});
it('does not anchor A notes to B while A is saving', async () => {
  state.phase = 'finalizing';
  state.recording = {
    meetingId: 'test-b',
    status: 'recording',
    elapsedMs: 24000,
    liveCaptionsWarning: null,
  };
  await render();
  await saveNote();
  expect(state.addNote).toHaveBeenCalledWith('Synthetic note', 0);
  expect(container.textContent).not.toContain('anchors to');
});
it('does not anchor post-stop notes to the last stopped clock', async () => {
  state.phase = 'finalizing';
  state.recording.meetingId = null;
  state.recording.status = 'stopped';
  await render();
  await saveNote();
  expect(state.addNote).toHaveBeenCalledWith('Synthetic note', 0);
});
it.each(['paused', 'finalizing'])(
  'passes %s through the Audio Playback transcript',
  async (phase) => {
    state.phase = phase;
    state.recording.status = phase === 'paused' ? 'paused' : 'stopped';
    await render('playback');
    expect(container.querySelector('[data-testid="transcript-phase"]')?.textContent).toBe(phase);
  }
);

it('keeps pause notes on the same media timeline', async () => {
  state.phase = 'paused';
  state.recording.status = 'paused';
  await render();
  await saveNote();
  expect(state.addNote).toHaveBeenCalledWith('Synthetic note', 3661000);
});
it('rejects a different recorder id even before the page receives a phase update', async () => {
  state.recording.meetingId = 'test-b';
  state.recording.elapsedMs = 23000;
  await render();
  await saveNote();
  expect(state.addNote).toHaveBeenCalledWith('Synthetic note', 0);
});
