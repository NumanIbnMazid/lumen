// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { VocabularyLibrary } from './VocabularyLibrary.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

interface Term {
  term: string;
  sounds_like: string[];
}

let stored: Term[] = [];
let rejectNextSave = false;
let rejectReadAfterSave = false;
let readFails = false;
const calls: Array<{ command: string; args: unknown }> = [];

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(async (command: string, args: Record<string, unknown>) => {
    calls.push({ command, args });
    if (command === 'get_custom_vocabulary') {
      if (readFails) throw new Error('SYNTHETIC_PRIVATE_READ_FAILURE');
      return stored;
    }
    if (command === 'save_custom_vocabulary') {
      if (rejectNextSave) throw new Error('disk full');
      const submitted = (args.terms as Term[]) ?? [];
      // Mirror the backend rule the user actually sees: a term under two
      // characters, or a case-insensitive duplicate, cannot be used.
      const kept: Term[] = [];
      for (const entry of submitted) {
        const term = entry.term.trim();
        if (term.length < 2) continue;
        if (kept.some((k) => k.term.toLowerCase() === term.toLowerCase())) continue;
        kept.push({ term, sounds_like: entry.sounds_like ?? [] });
      }
      stored = kept;
      if (rejectReadAfterSave) readFails = true;
      return { stored: kept.length, rejected: submitted.length - kept.length };
    }
    return null;
  }),
}));

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  stored = [];
  rejectNextSave = false;
  rejectReadAfterSave = false;
  readFails = false;
  calls.length = 0;
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root.unmount());
  container.remove();
  vi.clearAllMocks();
});

async function flush() {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
}

function typeInto(label: string, value: string) {
  const input = container.querySelector<HTMLInputElement>(`input[aria-label="${label}"]`);
  expect(input, `expected an input labelled ${label}`).toBeTruthy();
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
  act(() => {
    setter?.call(input, value);
    input?.dispatchEvent(new Event('input', { bubbles: true }));
  });
}

function clickButton(text: string) {
  const button = Array.from(container.querySelectorAll('button')).find(
    (b) => b.textContent?.trim() === text
  );
  expect(button, `expected a button labelled ${text}`).toBeTruthy();
  act(() => button?.click());
}

async function render() {
  await act(async () => root.render(<VocabularyLibrary />));
  await flush();
}

describe('custom vocabulary library', () => {
  it('reads the stored library on mount', async () => {
    stored = [{ term: 'Contoso', sounds_like: [] }];
    await render();
    expect(container.textContent).toContain('Contoso');
    expect(calls[0]?.command).toBe('get_custom_vocabulary');
  });

  /** The overlay window shipped finished and unreachable; this asserts the wire. */
  it('actually sends a typed term to the backend', async () => {
    await render();
    typeInto('Vocabulary term', 'Northwind Traders');
    clickButton('Add term');
    await flush();

    const save = calls.find((c) => c.command === 'save_custom_vocabulary');
    expect(save, 'the add button must reach save_custom_vocabulary').toBeTruthy();
    expect((save?.args as { terms: Term[] }).terms).toEqual([
      { term: 'Northwind Traders', sounds_like: [] },
    ]);
    expect(container.textContent).toContain('Northwind Traders');
  });

  it('carries pronunciations and splits them on commas', async () => {
    await render();
    typeInto('Vocabulary term', 'Numan');
    typeInto('Sounds like', 'new man, noo man');
    clickButton('Add term');
    await flush();

    const save = calls.filter((c) => c.command === 'save_custom_vocabulary').at(-1);
    expect((save?.args as { terms: Term[] }).terms[0]?.sounds_like).toEqual(['new man', 'noo man']);
  });

  it('says how many terms could not be used instead of dropping them quietly', async () => {
    stored = [{ term: 'Contoso', sounds_like: [] }];
    await render();
    typeInto('Vocabulary term', 'a');
    clickButton('Add term');
    await flush();
    expect(container.textContent).toContain('could not be used');
  });

  it('clears the input only when the save succeeded', async () => {
    await render();
    rejectNextSave = true;
    typeInto('Vocabulary term', 'Northwind');
    clickButton('Add term');
    await flush();

    const input = container.querySelector<HTMLInputElement>('input[aria-label="Vocabulary term"]');
    expect(input?.value).toBe('Northwind');
    expect(container.textContent).toContain('Your draft is still available');
  });

  it('removes a term', async () => {
    stored = [
      { term: 'Contoso', sounds_like: [] },
      { term: 'Northwind', sounds_like: [] },
    ];
    await render();
    const remove = container.querySelector<HTMLButtonElement>(
      'button[aria-label="Remove Contoso"]'
    );
    act(() => remove?.click());
    await flush();
    expect(container.textContent).not.toContain('Contoso');
    expect(container.textContent).toContain('Northwind');
  });

  it('tells the reader that terms leave the device and are not retroactive', async () => {
    await render();
    const text = container.textContent ?? '';
    expect(text).toContain('sent to your transcription provider');
    expect(text).toContain('cannot correct words already transcribed');
  });
});

it('reports saved-but-refresh-failed honestly and retries only the read before further edits', async () => {
  await render();
  rejectReadAfterSave = true;
  typeInto('Vocabulary term', 'Synthetic saved term');
  clickButton('Add term');
  await flush();
  expect(stored).toEqual([{ term: 'Synthetic saved term', sounds_like: [] }]);
  expect(container.textContent).toContain(
    'Saved 1 terms, but the updated list could not be loaded'
  );
  expect(container.textContent).not.toContain('unchanged');
  expect(container.textContent).not.toContain('SYNTHETIC_PRIVATE_READ_FAILURE');
  expect(container.querySelector<HTMLInputElement>('[aria-label="Vocabulary term"]')?.value).toBe(
    ''
  );
  typeInto('Vocabulary term', 'Another synthetic term');
  expect(
    [...container.querySelectorAll('button')].find((button) => button.textContent === 'Add term')
      ?.disabled
  ).toBe(true);
  readFails = false;
  clickButton('Refresh vocabulary');
  await flush();
  expect(container.textContent).toContain('Synthetic saved term');
  expect(calls.filter((call) => call.command === 'save_custom_vocabulary')).toHaveLength(1);
});
