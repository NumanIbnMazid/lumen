// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { userMessageForQuotaReason } from '../lib/userFacingError.js';
import { Pulse } from './Pulse.js';
const state = vi.hoisted(() => ({
  recording: {
    status: 'idle',
    meetingId: null as string | null,
    elapsedMs: 0,
    audioLevel: 0,
    transcriptionBackend: null as string | null,
    liveCaptionsWarning: null as string | null,
    liveCaptionsBlockedReason: null as string | null,
    liveCaptionsWarningDismissed: false,
    systemAudioWarning: null,
    error: null,
    pause: vi.fn(),
    resume: vi.fn(),
    stop: vi.fn(),
    dismissError: vi.fn(),
    dismissLiveCaptionsWarning: vi.fn(),
    dismissSystemAudioWarning: vi.fn(),
  },
  entitlement: { minutesRemaining: 0 },
  empty: [],
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({ setSize: vi.fn(async () => {}), minimize: vi.fn(async () => {}) }),
}));
vi.mock('../hooks/useRecording.js', () => ({
  useRecording: () => state.recording,
  useRecordingStable: () => state.recording,
}));
vi.mock('../hooks/useCloudEntitlements.js', () => ({
  useCloudEntitlements: () => ({ entitlement: state.entitlement }),
}));
vi.mock('../hooks/useSettings.js', () => ({
  useSettings: () => ({ settings: null, save: vi.fn(), saving: false }),
}));
vi.mock('../hooks/useTranscript.js', () => ({
  useTranscriptFinals: () => state.empty,
  useTranscriptPartial: () => null,
}));
(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let root: Root;
let container: HTMLDivElement;
async function render() {
  await act(async () => root.render(<Pulse />));
}
beforeEach(() => {
  state.recording.status = 'idle';
  state.recording.meetingId = null;
  state.recording.transcriptionBackend = null;
  state.recording.liveCaptionsWarning = null;
  state.recording.liveCaptionsBlockedReason = null;
  state.recording.liveCaptionsWarningDismissed = false;
  state.entitlement.minutesRemaining = 0;
  container = document.createElement('div');
  root = createRoot(container);
});
afterEach(() => act(() => root.unmount()));
it('does not turn stale preloaded zero minutes into a refusal after capture starts', async () => {
  await render(); // Hidden Pulse loaded the old zero-minute snapshot.
  state.recording.status = 'recording';
  state.recording.meetingId = 'test-live';
  state.recording.transcriptionBackend = 'meta';
  await render(); // Native stream started successfully; Pulse's account snapshot is unchanged.
  expect(container.querySelector('[data-kind="blocked"]')).toBeNull();
  expect(container.textContent).not.toContain(userMessageForQuotaReason('minutes_exhausted'));
  expect(container.querySelector('.lumen-pill-live')?.textContent).toBe('Live');
});
it('still presents an actual backend quota refusal even with a positive local balance', async () => {
  state.entitlement.minutesRemaining = 60;
  state.recording.status = 'recording';
  state.recording.meetingId = 'test-live';
  state.recording.liveCaptionsWarning = userMessageForQuotaReason('minutes_exhausted');
  state.recording.liveCaptionsBlockedReason = 'minutes_exhausted';
  state.recording.liveCaptionsWarningDismissed = true;
  await render();
  expect(container.querySelector('[data-kind="blocked"]')).not.toBeNull();
  expect(container.textContent).toContain(state.recording.liveCaptionsWarning);
  expect(
    [...container.querySelectorAll('.lumen-pill')].some((node) => node.textContent === 'Off')
  ).toBe(true);
});
it('preserves the typed sign-in remedy when the backend refuses the stream', async () => {
  state.recording.status = 'recording';
  state.recording.meetingId = 'test-live';
  state.recording.liveCaptionsWarning = 'Sign in to use live captions.';
  state.recording.liveCaptionsBlockedReason = 'not_signed_in';
  await render();
  expect(container.querySelector('[data-kind="blocked"]')).not.toBeNull();
  expect(
    [...container.querySelectorAll('button')].some((node) =>
      node.textContent?.includes('Go to Storage & backup')
    )
  ).toBe(true);
});
