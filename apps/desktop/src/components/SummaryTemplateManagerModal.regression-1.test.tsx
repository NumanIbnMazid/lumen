// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { Settings } from '../hooks/useSettings.js';
import { SummaryTemplateManagerModal } from './SummaryTemplateManagerModal.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

// Regression: ISSUE-001 — closing the template manager from body focus lost the opener
// Found by /qa on 2026-07-19
// Report: .gstack/qa-reports/qa-report-localhost-1465-2026-07-19.md

const settings = {
  configRevision: 1,
  summaryTemplate: 'smart_recap',
  summaryCustomTemplates: [],
  summaryOutputLanguage: 'en',
  summaryDetailLevel: 'standard',
  summaryExtraInstructions: '',
} as unknown as Settings;

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root.unmount());
  container.remove();
  document.body.replaceChildren();
});

describe('SummaryTemplateManagerModal focus restoration', () => {
  it('returns focus to the recap template trigger when body held focus on open', async () => {
    const render = (open: boolean) => (
      <>
        <button type="button" aria-label="Recap template">
          Smart Recap
        </button>
        <SummaryTemplateManagerModal
          open={open}
          onClose={() => undefined}
          settings={settings}
          save={async (next) => next}
          onApplyTemplate={() => undefined}
        />
      </>
    );

    expect(document.activeElement).toBe(document.body);
    await act(async () => root.render(render(true)));
    await act(async () => root.render(render(false)));

    expect(document.activeElement).toBe(
      document.querySelector<HTMLElement>('[aria-label="Recap template"]')
    );
  });
});
