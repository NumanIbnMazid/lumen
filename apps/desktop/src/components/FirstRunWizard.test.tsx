// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { Settings } from '../hooks/useSettings.js';
import { FirstRunWizard } from './FirstRunWizard.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const baseSettings = {
  theme: 'system',
  recordingsDirectory: null,
  speechmaticsApiKey: null,
  transcriptionLanguage: 'auto',
  firstRunComplete: false,
} as unknown as Settings;

describe('FirstRunWizard', () => {
  let container: HTMLDivElement | null = null;
  let root: Root | null = null;

  beforeEach(() => {
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
  });

  afterEach(() => {
    act(() => {
      root?.unmount();
    });
    if (container?.parentNode) container.parentNode.removeChild(container);
    container = null;
    root = null;
  });

  it('runs welcome → optional cloud → ready across three steps', async () => {
    const onComplete = vi.fn();
    await act(async () => {
      root?.render(<FirstRunWizard initialSettings={baseSettings} onComplete={onComplete} />);
    });
    expect(container?.textContent).toContain('Step 1 of 3');
    expect(container?.textContent).toMatch(/Lumen plan/i);
    expect(container?.textContent).not.toContain('Cloud library (optional)');

    await act(async () => {
      const buttons = container?.querySelectorAll('button');
      const continueBtn = [...(buttons ?? [])].find((b) => b.textContent?.includes('Continue'));
      continueBtn?.click();
    });
    expect(container?.textContent).toContain('Step 2 of 3');
    expect(container?.textContent).toContain('Cloud library (optional)');

    await act(async () => {
      const buttons = container?.querySelectorAll('button');
      const continueBtn = [...(buttons ?? [])].find((b) => b.textContent === 'Stay local for now');
      continueBtn?.click();
    });
    expect(container?.textContent).toContain('Step 3 of 3');
    expect(container?.textContent).toContain("You're ready");
  });
});
