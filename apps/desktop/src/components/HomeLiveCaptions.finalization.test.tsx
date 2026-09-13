// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { HomeLiveCaptions } from './HomeLiveCaptions.js';
const bridge = vi.hoisted(() => ({
  listeners: new Map<string, Set<(event: { payload: unknown }) => void>>(),
  rows: new Map<string, string>(),
  recording: {
    meetingId: 'test-a' as string | null,
    status: 'recording',
    elapsedMs: 5000,
    liveCaptionsWarning: null,
    systemAudioWarning: null,
  },
}));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(async (_command: string, args: { id: string }) => ({
    id: args.id,
    status: bridge.rows.get(args.id) ?? 'recording',
  })),
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (name: string, callback: (event: { payload: unknown }) => void) => {
    const listeners = bridge.listeners.get(name) ?? new Set();
    listeners.add(callback);
    bridge.listeners.set(name, listeners);
    return () => listeners.delete(callback);
  }),
}));
vi.mock('../hooks/useRecording.js', () => ({
  useRecording: () => bridge.recording,
  useRecordingStable: () => bridge.recording,
}));
vi.mock('./LiveTranscript.js', () => ({
  LiveTranscript: ({
    meetingId,
    recordingPhase,
  }: { meetingId: string; recordingPhase: string }) => (
    <div data-testid="captions" data-phase={recordingPhase}>
      {meetingId}
    </div>
  ),
}));
(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let root: Root;
let container: HTMLDivElement;
async function render() {
  await act(async () =>
    root.render(
      <MemoryRouter>
        <HomeLiveCaptions />
      </MemoryRouter>
    )
  );
}
async function emit(name: string, payload: unknown) {
  await act(async () => {
    for (const cb of bridge.listeners.get(name) ?? []) cb({ payload });
  });
}
beforeEach(() => {
  window.sessionStorage.clear();
  bridge.rows.clear();
  bridge.listeners.clear();
  bridge.recording.meetingId = 'test-a';
  bridge.recording.status = 'recording';
  container = document.createElement('div');
  root = createRoot(container);
});
afterEach(() => act(() => root.unmount()));
it('retains the finishing transcript after production Stop clears the active meeting id', async () => {
  await render();
  const captions = container.querySelector('[data-testid="captions"]');
  bridge.recording.status = 'stopping';
  await render();
  bridge.recording.status = 'stopped';
  bridge.recording.meetingId = null;
  await emit('recording-stopped', 'test-a');
  await render();
  expect(container.querySelector('[data-testid="captions"]')).toBe(captions);
  expect(captions?.getAttribute('data-phase')).toBe('finalizing');
  bridge.recording.status = 'idle';
  await render();
  expect(container.textContent).toContain('Saving recording…');
  bridge.rows.set('test-a', 'done');
  await emit('recording-finalized', { meetingId: 'test-a', durationMs: 5000 });
  expect(container.querySelector('[data-testid="captions"]')).toBeNull();
});
it('does not let a prior finalization hide the next recording', async () => {
  await render();
  bridge.recording.status = 'stopped';
  bridge.recording.meetingId = null;
  await emit('recording-stopped', 'test-a');
  await render();
  bridge.recording.status = 'recording';
  bridge.recording.meetingId = 'test-b';
  await render();
  await emit('recording-finalized', { meetingId: 'test-a', durationMs: 5000 });
  expect(container.querySelector('[data-testid="captions"]')?.textContent).toBe('test-b');
  expect(container.querySelector('[data-testid="captions"]')?.getAttribute('data-phase')).toBe(
    'recording'
  );
});
it('ends the retained saving panel on its own failure event', async () => {
  await render();
  bridge.recording.status = 'stopped';
  bridge.recording.meetingId = null;
  await emit('recording-stopped', 'test-a');
  await render();
  expect(container.textContent).toContain('Saving recording…');
  await emit('recording-finalize-failed', {
    meetingId: 'test-a',
    message: 'Synthetic save failure',
  });
  expect(container.querySelector('[data-testid="captions"]')).toBeNull();
});
