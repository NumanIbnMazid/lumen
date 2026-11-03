// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const eventListeners = new Map<string, Set<(event: { payload: unknown }) => void>>();
const invokeWithFeedbackCalls: string[] = [];
const feedbackOk = new Map<string, boolean>();
let captureActive: boolean | Error | Promise<boolean> = false;

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string) => {
    switch (cmd) {
      case 'start_recording':
        return Promise.resolve({
          meetingId: 'meeting-b',
          systemAudioActive: false,
          systemAudioWarning: null,
        });
      case 'is_recording_active':
        return captureActive instanceof Error
          ? Promise.reject(captureActive)
          : Promise.resolve(captureActive);
      case 'get_active_meeting_id':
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
    return Promise.resolve(() => {
      const current = eventListeners.get(event);
      current?.delete(handler);
    });
  }),
}));

vi.mock('../lib/globalErrorHandlers.js', () => ({
  presentAppError: vi.fn(),
}));

vi.mock('../lib/invokeWithFeedback.js', () => ({
  invokeWithFeedback: vi.fn(async <T,>(cmd: string) => {
    invokeWithFeedbackCalls.push(cmd);
    return {
      ok: feedbackOk.get(cmd) ?? true,
      data: undefined as T,
    };
  }),
}));

import { useRecording } from './useRecording.js';

type Snapshot = ReturnType<typeof useRecording>;
let latest: Snapshot | null = null;

function Probe() {
  latest = useRecording();
  return null;
}

async function flush() {
  await new Promise<void>((r) => setTimeout(r, 0));
}

function emit(event: string, payload: unknown) {
  const listeners = eventListeners.get(event);
  if (!listeners) return;
  for (const handler of listeners) {
    handler({ payload });
  }
}

describe('useRecording stop/start race remediation', () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    latest = null;
    eventListeners.clear();
    invokeWithFeedbackCalls.length = 0;
    feedbackOk.clear();
    captureActive = false;
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
  });

  afterEach(async () => {
    await act(async () => {
      root.unmount();
    });
    container.remove();
  });

  it('ignores stale recording-stopped events for another meeting', async () => {
    await act(async () => {
      root.render(<Probe />);
    });
    await act(async () => {
      await flush();
    });

    expect(latest).not.toBeNull();
    await act(async () => {
      await latest?.start();
    });
    expect(latest?.status).toBe('recording');
    expect(latest?.meetingId).toBe('meeting-b');

    await act(async () => {
      emit('recording-stopped', 'meeting-a');
    });

    expect(latest?.status).toBe('recording');
    expect(latest?.meetingId).toBe('meeting-b');
  });

  it('closes overlay/pulse and surfaces error when stop_recording is not-ok', async () => {
    feedbackOk.set('stop_recording', false);

    await act(async () => {
      root.render(<Probe />);
    });
    await act(async () => {
      await flush();
    });

    await act(async () => {
      await latest?.start();
    });
    await act(async () => {
      await latest?.stop();
    });

    expect(invokeWithFeedbackCalls).toContain('close_overlay_window');
    expect(invokeWithFeedbackCalls).toContain('hide_pulse_window');
    expect(latest?.status).toBe('idle');
    expect(latest?.error).toContain('Could not stop recording');
  });

  it.each([true, new Error('bridge unavailable')])(
    'keeps Stop available when capture is active or cannot be confirmed: %s',
    async (active) => {
      feedbackOk.set('stop_recording', false);
      await act(async () => {
        root.render(<Probe />);
        await flush();
      });
      await act(async () => {
        await latest?.start();
      });
      captureActive = active;
      invokeWithFeedbackCalls.length = 0;
      await act(async () => {
        await latest?.stop();
      });
      expect(latest?.status).toBe('recording');
      expect(latest?.meetingId).toBe('meeting-b');
      expect(latest?.error).toMatch(/Stop again/);
      expect(invokeWithFeedbackCalls).not.toContain('hide_pulse_window');
      expect(invokeWithFeedbackCalls).not.toContain('close_overlay_window');
      await act(async () => {
        await latest?.stop();
      });
      expect(
        invokeWithFeedbackCalls.filter((command) => command === 'stop_recording')
      ).toHaveLength(2);
    }
  );

  it('retains capture controls when opening Pulse and rollback both fail', async () => {
    feedbackOk.set('open_pulse_window', false);
    feedbackOk.set('stop_recording', false);
    captureActive = true;
    await act(async () => {
      root.render(<Probe />);
      await flush();
    });
    await act(async () => {
      await latest?.start();
    });
    expect(latest?.status).toBe('recording');
    expect(latest?.meetingId).toBe('meeting-b');
    expect(latest?.error).toContain('Could not open the recording window');
    expect(latest?.error).toContain('Press Stop again');
    expect(invokeWithFeedbackCalls).not.toContain('hide_pulse_window');
  });

  it('does not resurrect capture when stopped arrives during error reconciliation', async () => {
    feedbackOk.set('stop_recording', false);
    await act(async () => {
      root.render(<Probe />);
      await flush();
    });
    await act(async () => {
      await latest?.start();
    });
    let rejectStatus!: (reason: unknown) => void;
    captureActive = new Promise<boolean>((_, reject) => {
      rejectStatus = reject;
    });
    await act(async () => {
      const stopping = latest?.stop();
      await Promise.resolve();
      emit('recording-stopped', 'meeting-b');
      rejectStatus(new Error('bridge disconnected'));
      await stopping;
    });
    expect(latest?.status).toBe('stopped');
    expect(latest?.meetingId).toBeNull();
  });

  it('closes overlay/pulse when recording-stopped fires after a successful stop', async () => {
    await act(async () => {
      root.render(<Probe />);
    });
    await act(async () => {
      await flush();
    });

    await act(async () => {
      await latest?.start();
    });
    invokeWithFeedbackCalls.length = 0;

    await act(async () => {
      void latest?.stop();
      emit('recording-stopped', 'meeting-b');
      await flush();
    });

    expect(invokeWithFeedbackCalls).toContain('close_overlay_window');
    expect(invokeWithFeedbackCalls).toContain('hide_pulse_window');
    expect(latest?.status).toBe('stopped');
  });
});
