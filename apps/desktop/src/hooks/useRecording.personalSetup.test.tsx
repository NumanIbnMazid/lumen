// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({ invoke: vi.fn(), presentAppError: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('../lib/globalErrorHandlers.js', () => ({ presentAppError: mocks.presentAppError }));
vi.mock('../lib/invokeWithFeedback.js', () => ({
  invokeWithFeedback: async (command: string, args?: Record<string, unknown>) => ({
    ok: true,
    data: await mocks.invoke(command, args),
  }),
}));

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
type Snapshot = ReturnType<typeof import('./useRecording.js').useRecording>;
let latest: Snapshot;
let root: Root;
let container: HTMLDivElement;

beforeEach(async () => {
  vi.resetModules();
  mocks.invoke.mockReset();
  mocks.presentAppError.mockReset();
  mocks.invoke.mockImplementation(async (command: string) => {
    if (command === 'start_recording') {
      return {
        meetingId: 'synthetic-recording',
        systemAudioActive: false,
        systemAudioWarning: null,
      };
    }
    if (command === 'is_recording_active') return true;
    return null;
  });
  const { useRecording } = await import('./useRecording.js');
  function Probe() {
    latest = useRecording();
    return null;
  }
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
  await act(async () => {
    root.render(<Probe />);
  });
});

afterEach(async () => {
  await act(async () => {
    root.unmount();
  });
  container.remove();
});

describe('personal recording without optional captions', () => {
  it.each([
    ['Speechmatics API key not configured. Add it in Settings → Speechmatics.', 'Speechmatics'],
    ['LIVE_CAPTIONS_NOT_CONFIGURED:soniox', 'Soniox'],
    ['LIVE_CAPTIONS_NOT_CONFIGURED:elevenlabs', 'ElevenLabs'],
  ])('keeps capture running with setup guidance for %s', async (failure, provider) => {
    const base = mocks.invoke.getMockImplementation();
    mocks.invoke.mockImplementation(async (command: string, args: Record<string, unknown>) => {
      if (command === 'start_transcription') throw failure;
      return base?.(command, args);
    });
    await act(async () => {
      await latest.start();
    });
    expect(latest.status).toBe('recording');
    expect(latest.meetingId).toBe('synthetic-recording');
    expect(latest.error).toBeNull();
    expect(latest.liveCaptionsBlockedReason).toBe('no_live_transcription_key');
    expect(latest.liveCaptionsWarning).toContain(provider);
    expect(latest.liveCaptionsWarning).toContain('Settings');
    expect(mocks.presentAppError).not.toHaveBeenCalled();
    expect(mocks.invoke.mock.calls.some(([command]) => command === 'stop_recording')).toBe(false);
  });
});
