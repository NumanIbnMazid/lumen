// @vitest-environment happy-dom
/**
 * Contract test for `useRecording.start()`'s IPC ordering.
 *
 * History — the Windows "blank Pulse window" bug:
 *   `WebviewWindowBuilder::build()` shares the main UI thread with every
 *   cross-window `app.emit(...)` and with the Speechmatics WebSocket startup.
 *   When `start_transcription` ran before `open_pulse_window`, the new webview
 *   opened into a saturated main thread and stayed on a white, unresponsive
 *   shell. That was fixed first by serialising Pulse-before-transcription,
 *   then more fundamentally by preloading the Pulse webview at app startup
 *   (`build_pulse_window(.., visible: false)` in `main.rs`).
 *
 * Current contract — cold-start latency:
 *   With Pulse preloaded the main-thread race is gone, so we no longer have
 *   to serialise. `start_recording` itself now kicks off the Speechmatics WS
 *   handshake on the Rust side as soon as audio capture succeeds, and the
 *   frontend fires `open_pulse_window` + `start_transcription` in parallel
 *   (the latter is idempotent — a no-op when the Rust-side kick-off already
 *   started Speechmatics). This pins:
 *     1) `start_recording` runs first (we cannot open Pulse for a meeting
 *        that does not exist yet, and we cannot stream audio that has not
 *        started capturing).
 *     2) Both Pulse-show and start_transcription are dispatched *during*
 *        `start()`, not serialised — so the WS handshake (already in flight
 *        from the Rust kick-off) is not blocked on Pulse and vice versa.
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

  it('dispatches open_pulse_window and start_transcription after start_recording', async () => {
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

    // start_recording must come first — Pulse needs a meeting_id, and the
    // Rust-side Speechmatics kick-off happens inside start_recording.
    expect(startIdx).toBeGreaterThanOrEqual(0);
    expect(pulseIdx).toBeGreaterThan(startIdx);
    expect(transcribeIdx).toBeGreaterThan(startIdx);

    // open_pulse_window and start_transcription are now dispatched in
    // parallel via Promise.all. Their relative order between each other is
    // implementation-defined (depends on JS microtask scheduling for the
    // mocked invoke), so we only assert both fire within start().
    expect(pulseIdx).toBeGreaterThanOrEqual(0);
    expect(transcribeIdx).toBeGreaterThanOrEqual(0);
  });
});
