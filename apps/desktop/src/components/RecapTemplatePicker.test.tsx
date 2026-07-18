// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RecapTemplatePicker } from './RecapTemplatePicker.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let container: HTMLDivElement;
let root: Root;

function setInputValue(element: HTMLInputElement, value: string): void {
  const descriptor = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value');
  descriptor?.set?.call(element, value);
  element.dispatchEvent(new Event('input', { bubbles: true }));
}

beforeEach(() => {
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
  Element.prototype.scrollIntoView = vi.fn();
});

afterEach(() => {
  act(() => root.unmount());
  container.remove();
  document.body.replaceChildren();
});

describe('RecapTemplatePicker', () => {
  it('searches by purpose, selects a result, and opens template management', async () => {
    const onChange = vi.fn();
    const onManageTemplates = vi.fn();
    await act(async () => {
      root.render(
        <RecapTemplatePicker
          variant="session"
          summaryCustomTemplates={[]}
          value="smart_recap"
          onChange={onChange}
          onManageTemplates={onManageTemplates}
        />
      );
    });

    await act(async () => {
      container.querySelector<HTMLButtonElement>('[aria-label="Recap template"]')?.click();
    });
    const search = document.body.querySelector<HTMLInputElement>('[role="combobox"]');
    expect(search).toBeInstanceOf(HTMLInputElement);
    await act(async () => setInputValue(search as HTMLInputElement, 'incident'));
    const options = [...document.body.querySelectorAll<HTMLElement>('[role="option"]')];
    expect(options).toHaveLength(1);
    expect(options[0]?.textContent).toContain('Incident / Postmortem');

    await act(async () => {
      options[0]?.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }));
    });
    expect(onChange).toHaveBeenCalledWith('incident_postmortem');

    await act(async () => {
      container.querySelector<HTMLButtonElement>('[aria-label="Recap template"]')?.click();
    });
    const manage = [...document.body.querySelectorAll('button')].find((button) =>
      button.textContent?.includes('View all templates')
    );
    await act(async () => manage?.click());
    expect(onManageTemplates).toHaveBeenCalledWith('browse');
  });
});
