// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { SparkButton } from './SparkButton.js';

const stop = vi.hoisted(() => vi.fn());
vi.mock('../hooks/useRecording.js', () => ({
  useRecording: () => ({
    status: 'recording',
    elapsedMs: 0,
    meetingId: 'synthetic-active',
    error: 'Could not open the recording window.',
    stop,
  }),
}));
vi.mock('../lib/invokeWithFeedback.js', () => ({ invokeWithFeedback: vi.fn() }));
(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

it('offers Stop in the main window when Pulse or recording recovery fails', async () => {
  const container = document.createElement('div');
  const root = createRoot(container);
  try {
    await act(async () => root.render(<SparkButton />));
    const button = container.querySelector('button');
    expect(button?.getAttribute('aria-label')).toBe('Stop recording');
    await act(async () => button?.click());
    expect(stop).toHaveBeenCalledTimes(1);
  } finally {
    await act(async () => root.unmount());
  }
});
