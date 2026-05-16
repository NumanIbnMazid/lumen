// @vitest-environment happy-dom
/**
 * Regression test for the Windows "blank Pulse window" bug.
 *
 * On Windows the Pulse `WebviewWindowBuilder::build()` shares the main UI
 * thread with every cross-window `app.emit(...)` and with the Speechmatics
 * WebSocket startup. If `start_transcription` runs *before* `open_pulse_window`
 * the new webview opens into a saturated main thread and stays on a white,
 * unresponsive shell whose OS title-bar buttons stop working.
 *
 * The fix in `useRecording.start()` is to open Pulse FIRST, then start the
 * transcription pipeline. This test pins that contract.
 */
import React, { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// React expects this flag when act() runs outside of a real renderer. Without
// it React emits "The current testing environment is not configured to support
// act(...)" noise that pollutes CI logs.
(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

interface InvokeCall {
  cmd: string;
  args: Record<string, unknown> | undefined;
}
const invokeCalls: InvokeCall[] = [];

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: Record<string, unknown>) => {
    invokeCalls.push({ cmd, args: args });
    switch (cmd) {
      case 'start_recording':
        return Promise.resolve({
          meetingId: 'm-test',
          systemAudioActive: false,
          systemAudioWarning: null,
        });
      case 'is_recording_active':
        return Promise.resolve(false);
      case 'get_active_meeting_id':
      case 'get_active_transcription_backend':
        return Promise.resolve(null);
      default:
        return Promise.resolve(undefined);
    }
  }),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(() => Promise.resolve(() => {})),
}));

vi.mock('../lib/globalErrorHandlers.js', () => ({
  presentAppError: vi.fn(),
}));

vi.mock('../lib/invokeWithFeedback.js', async () => {
  const core = await import('@tauri-apps/api/core');
  return {
    invokeWithFeedback: vi.fn(async <T,>(cmd: string, args?: Record<string, unknown>) => {
      const data = (await core.invoke(cmd, args)) as T;
      return { ok: true as const, data };
    }),
  };
});

import { useRecording } from './useRecording.js';

let capturedStart: (() => Promise<void>) | null = null;

function StartProbe() {
  const { start } = useRecording();
  React.useEffect(() => {
    capturedStart = start;
  }, [start]);
  return null;
}

async function flush() {
  await new Promise<void>((r) => setTimeout(r, 0));
}

describe('useRecording.start() — Windows Pulse blank-window regression', () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    invokeCalls.length = 0;
    capturedStart = null;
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

  it('opens the Pulse window BEFORE starting transcription', async () => {
    await act(async () => {
      root.render(<StartProbe />);
    });
    // Drain mount-time IPC (get_active_meeting_id, get_active_transcription_backend, …)
    await act(async () => {
      await flush();
    });
    invokeCalls.length = 0;

    expect(capturedStart).not.toBeNull();
    await act(async () => {
      await capturedStart?.();
    });

    const sequence = invokeCalls.map((c) => c.cmd);
    const startIdx = sequence.indexOf('start_recording');
    const pulseIdx = sequence.indexOf('open_pulse_window');
    const transcribeIdx = sequence.indexOf('start_transcription');

    expect(startIdx).toBeGreaterThanOrEqual(0);
    expect(pulseIdx).toBeGreaterThan(startIdx);
    expect(transcribeIdx).toBeGreaterThan(pulseIdx);
  });
});
