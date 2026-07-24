// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it, vi } from 'vitest';
import { TranscriptSpeakerCorrectionBadge } from './TranscriptSpeakerAssignMenu.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('TranscriptSpeakerCorrectionBadge', () => {
  it('announces the visible terminal speaker label', () => {
    const container = document.createElement('div');
    document.body.appendChild(container);
    const root = createRoot(container);
    act(() => {
      root.render(
        <TranscriptSpeakerCorrectionBadge
          currentLabel="Unknown speaker"
          labelStyle={{}}
          isOpen={false}
          onOpen={vi.fn()}
        />
      );
    });

    expect(container.querySelector('button')?.getAttribute('aria-label')).toBe(
      'Unknown speaker. Change speaker'
    );
    act(() => root.unmount());
    container.remove();
  });
});
