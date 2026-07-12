// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const eventListeners = new Map<string, Set<(event: { payload: unknown }) => void>>();
const coreInvokeCalls: string[] = [];
let isRecordingActive = false;
let activeMeetingId: string | null = null;

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string) => {
    coreInvokeCalls.push(cmd);
    switch (cmd) {
      case 'start_recording':
        return Promise.resolve({
          meetingId: 'meeting-b',
          systemAudioActive: false,
          systemAudioWarning: null,
        });
      case 'is_recording_active':
        return Promise.resolve(isRecordingActive);
      case 'get_active_meeting_id':
        return Promise.resolve(activeMeetingId);
      case 'get_active_transcription_backend':
        return Promise.resolve(null);
      default:
        return Promise.resolve(undefined);
    }
  }),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((event: string, handler: (event: { payload: unknown }) => void) => {
    const set = eventListeners.get(event) ?? new Set<(event: { payload: unknown }) => void>();
    set.add(handler);
    eventListeners.set(event, set);
    return Promise.resolve(() => eventListeners.get(event)?.delete(handler));
  }),
}));

vi.mock('../lib/globalErrorHandlers.js', () => ({ presentAppError: vi.fn() }));
vi.mock('../lib/invokeWithFeedback.js', () => ({
  invokeWithFeedback: vi.fn(async <T,>(cmd: string) => {
    coreInvokeCalls.push(cmd);
    return { ok: true, data: undefined as T };
  }),
}));

import { useRecording } from './useRecording.js';

let latest: ReturnType<typeof useRecording> | null = null;
function Probe() {
  latest = useRecording();
  return null;
}

function emit(event: string, payload: unknown) {
  for (const h of eventListeners.get(event) ?? []) h({ payload });
}

async function micro() {
  await act(async () => {
    for (let i = 0; i < 6; i++) await Promise.resolve();
  });
}

describe('useRecording stop watchdog + start re-entrancy', () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    vi.useFakeTimers();
    latest = null;
    eventListeners.clear();
    coreInvokeCalls.length = 0;
    isRecordingActive = false;
    activeMeetingId = null;
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
  });

  afterEach(() => {
    act(() => root.unmount());
    container.remove();
    vi.useRealTimers();
    vi.clearAllMocks();
  });

  // NOTE: the useRecording store is a module singleton whose state persists across
  // tests. This one runs FIRST so it sees the pristine initial 'idle' state.
  it('reconciles idle→recording when the backend is actually recording', async () => {
    await act(async () => {
      root.render(<Probe />);
    });
    await micro();
    expect(latest?.status).toBe('idle');

    // Backend is recording, but the UI is stuck idle (the desync).
    isRecordingActive = true;
    activeMeetingId = 'meeting-live';

    // The 1200ms meeting-id poll should now reconcile from idle.
    await act(async () => {
      vi.advanceTimersByTime(1200);
    });
    await micro();

    expect(latest?.status).toBe('recording');
    expect(latest?.meetingId).toBe('meeting-live');
  });

  it('un-sticks "Stopping…" via the watchdog when recording-stopped is dropped', async () => {
    await act(async () => {
      root.render(<Probe />);
    });
    await micro();
    await act(async () => {
      await latest?.start();
    });
    expect(latest?.status).toBe('recording');

    // Stop, but the `recording-stopped` event NEVER fires (dropped).
    await act(async () => {
      void latest?.stop();
    });
    await micro();
    expect(latest?.status).toBe('stopping');

    // Watchdog fires; backend confirms not recording → force stopped, then idle.
    isRecordingActive = false;
    await act(async () => {
      vi.advanceTimersByTime(4000);
    });
    await micro();
    expect(latest?.status).toBe('stopped');

    await act(async () => {
      vi.advanceTimersByTime(1500);
    });
    await micro();
    expect(latest?.status).toBe('idle');

    // stoppingInFlight was cleared, so a fresh Start works (not blocked).
    await act(async () => {
      await latest?.start();
    });
    expect(latest?.status).toBe('recording');
  });

  it('does not fire a second start_recording on a double-click during a slow start', async () => {
    await act(async () => {
      root.render(<Probe />);
    });
    await micro();

    await act(async () => {
      const p1 = latest?.start();
      const p2 = latest?.start(); // second click while the first is in flight → guarded
      await Promise.all([p1, p2]);
    });

    const startCount = coreInvokeCalls.filter((c) => c === 'start_recording').length;
    expect(startCount).toBe(1);
    expect(latest?.status).toBe('recording');
  });

  it('does not flicker paused→recording on a stale heartbeat within the grace window', async () => {
    await act(async () => {
      root.render(<Probe />);
    });
    await micro();
    await act(async () => {
      await latest?.start();
    });
    await act(async () => {
      await latest?.pause();
    });
    expect(latest?.status).toBe('paused');

    // A heartbeat emitted just before Rust registered the pause (isPaused:false)
    // arriving inside the grace window must NOT flip us back to recording.
    await act(async () => {
      emit('recording-state', { durationMs: 1000, audioLevel: 0.1, muted: false, isPaused: false });
    });
    await micro();
    expect(latest?.status).toBe('paused');

    // After the grace window, heartbeats take over again.
    await act(async () => {
      vi.advanceTimersByTime(1001);
    });
    await act(async () => {
      emit('recording-state', { durationMs: 1200, audioLevel: 0.1, muted: false, isPaused: false });
    });
    await micro();
    expect(latest?.status).toBe('recording');
  });
});
