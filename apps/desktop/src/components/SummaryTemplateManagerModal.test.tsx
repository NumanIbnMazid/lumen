// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Settings } from '../hooks/useSettings.js';
import { SummaryTemplateManagerModal } from './SummaryTemplateManagerModal.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const personalTemplate = {
  id: 'personal-1',
  name: 'Executive update',
  icon: 'document-text',
  createdBy: 'you' as const,
  sessionContext: 'A weekly leadership update.',
  sections: [
    {
      id: 'personal-1-s1',
      title: 'Outcome',
      details: 'State the result and supporting evidence.',
      group: '',
    },
  ],
  instructions: 'Use only meeting evidence and write for leadership.',
};

function settings(): Settings {
  return {
    configRevision: 1,
    summaryTemplate: 'smart_recap',
    summaryCustomTemplates: [personalTemplate],
    summaryOutputLanguage: 'en',
    summaryDetailLevel: 'standard',
    summaryExtraInstructions: '',
  } as unknown as Settings;
}

function setInputValue(element: HTMLInputElement, value: string): void {
  const descriptor = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value');
  descriptor?.set?.call(element, value);
  element.dispatchEvent(new Event('input', { bubbles: true }));
}

function setTextareaValue(element: HTMLTextAreaElement, value: string): void {
  const descriptor = Object.getOwnPropertyDescriptor(window.HTMLTextAreaElement.prototype, 'value');
  descriptor?.set?.call(element, value);
  element.dispatchEvent(new Event('input', { bubbles: true }));
}

function button(label: string): HTMLButtonElement {
  const match = [...document.body.querySelectorAll('button')].find(
    (candidate) =>
      candidate.textContent?.trim() === label || candidate.textContent?.trim().includes(label)
  );
  if (!(match instanceof HTMLButtonElement)) throw new Error(`Button not found: ${label}`);
  return match;
}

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

describe('SummaryTemplateManagerModal draft workflow', () => {
  it('previews edits without autosaving and persists only after Save draft', async () => {
    const current = settings();
    const save = vi.fn(async (next: Settings) => next);

    await act(async () => {
      root.render(
        <SummaryTemplateManagerModal
          open
          onClose={() => undefined}
          settings={current}
          save={save}
          onApplyTemplate={() => undefined}
          startCreate
        />
      );
    });

    expect(document.body.textContent).toContain('Live output preview');
    expect(document.body.textContent).toContain('New draft');
    const title = document.body.querySelector('input[value="Untitled template"]');
    expect(title).toBeInstanceOf(HTMLInputElement);

    await act(async () => {
      setInputValue(title as HTMLInputElement, 'Customer handoff');
      const textareas = [...document.body.querySelectorAll('textarea')];
      setTextareaValue(textareas[0] as HTMLTextAreaElement, 'A customer delivery handoff.');
      setTextareaValue(
        textareas[1] as HTMLTextAreaElement,
        'Prioritize accepted scope, risks, owners, and evidence.'
      );
    });
    expect(document.body.textContent).toContain('Customer handoff');
    expect(save).not.toHaveBeenCalled();

    await act(async () => {
      button('Save draft').click();
      await Promise.resolve();
    });

    expect(save).toHaveBeenCalledTimes(1);
    const saved = save.mock.calls[0]?.[0];
    expect(
      saved?.summaryCustomTemplates.some((template) => template.name === 'Customer handoff')
    ).toBe(true);
  });

  it('restores the saved version when a personal draft is discarded', async () => {
    const current = settings();
    const save = vi.fn(async (next: Settings) => next);

    await act(async () => {
      root.render(
        <SummaryTemplateManagerModal
          open
          onClose={() => undefined}
          settings={current}
          save={save}
          onApplyTemplate={() => undefined}
        />
      );
    });
    await act(async () => button('Personal').click());
    await act(async () => button('Executive update').click());

    const title = document.body.querySelector('input[value="Executive update"]');
    expect(title).toBeInstanceOf(HTMLInputElement);
    await act(async () => setInputValue(title as HTMLInputElement, 'Changed title'));
    expect(document.body.textContent).toContain('Unsaved changes');

    await act(async () => button('Discard draft').click());
    expect(document.body.querySelector('input[value="Executive update"]')).toBeInstanceOf(
      HTMLInputElement
    );
    expect(save).not.toHaveBeenCalled();
  });
});
