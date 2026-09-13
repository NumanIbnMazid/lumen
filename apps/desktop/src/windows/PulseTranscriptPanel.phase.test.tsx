// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { PulseTranscriptPanel } from './PulseTranscriptPanel.js';
vi.mock('../hooks/useTranscript.js', () => ({
  useTranscriptFinals: () => [],
  useTranscriptPartial: () => null,
}));
(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
it('shows pause and saving states instead of listening while retaining the caption panel', async () => {
  const container = document.createElement('div');
  const root = createRoot(container);
  try {
    await act(async () =>
      root.render(
        <PulseTranscriptPanel
          meetingId="test-a"
          showRecordingChrome
          expandedWindowHeight={480}
          recordingPhase="paused"
        />
      )
    );
    expect(container.textContent).toContain('Paused');
    expect(container.textContent).toContain('recording timeline continues');
    expect(container.textContent).not.toContain('Listening…');
    await act(async () =>
      root.render(
        <PulseTranscriptPanel
          meetingId="test-a"
          showRecordingChrome
          expandedWindowHeight={480}
          recordingPhase="finalizing"
        />
      )
    );
    expect(container.textContent).toContain('Saving recording…');
    expect(container.textContent).not.toContain('Listening…');
  } finally {
    act(() => root.unmount());
  }
});
