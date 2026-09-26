import { invoke } from '@tauri-apps/api/core';
// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { useRecording } from '../hooks/useRecording.js';
import { installDevBrowserMock } from './devBrowserMock.js';
import { formatRecordingClock } from './sessionFormat.js';
(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let root: Root;
let container: HTMLDivElement;
let recording: ReturnType<typeof useRecording>;
function Clock() {
  recording = useRecording();
  return <output>{formatRecordingClock(recording.elapsedMs)}</output>;
}
beforeEach(async () => {
  vi.useFakeTimers();
  installDevBrowserMock();
  container = document.createElement('div');
  root = createRoot(container);
  await act(async () => root.render(<Clock />));
});
afterEach(async () => {
  await act(async () => {
    await invoke('stop_recording');
    root.unmount();
  });
  vi.useRealTimers();
});
it('returns a numeric duration for the pre-heartbeat fallback poll', async () => {
  expect(await invoke('get_recording_duration_ms')).toBe(0);
  await act(async () => recording.start());
  expect(container.textContent).toBe('00:00');
  expect(await invoke('get_recording_duration_ms')).toBe(0);
  await act(async () => vi.advanceTimersByTime(1100));
  expect(await invoke('get_recording_duration_ms')).toBe(1100);
  expect(container.textContent).toBe('00:01');
});
it('keeps a valid paused clock through heartbeat fallback polling', async () => {
  await act(async () => recording.start());
  await act(async () => vi.advanceTimersByTime(1100));
  await act(async () => recording.pause());
  await act(async () => vi.advanceTimersByTime(1500));
  expect(recording.status).toBe('paused');
  expect(recording.elapsedMs).toBeGreaterThan(1100);
  expect(Number.isFinite(recording.elapsedMs)).toBe(true);
  expect(container.textContent).not.toBe('—');
});
