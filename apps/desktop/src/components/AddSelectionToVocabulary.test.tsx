// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  AddSelectionToVocabulary,
  normalizeSelection,
  selectionIsUsableAsTerm,
} from './AddSelectionToVocabulary.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const calls: Array<{ command: string; args: unknown }> = [];
let alreadyPresent = false;

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(async (command: string, args: Record<string, unknown>) => {
    calls.push({ command, args });
    if (command === 'add_custom_vocabulary_term') return !alreadyPresent;
    return null;
  }),
}));

let container: HTMLDivElement;
let root: Root;

function selectText(text: string) {
  vi.spyOn(window, 'getSelection').mockReturnValue({
    toString: () => text,
  } as unknown as Selection);
  act(() => {
    document.dispatchEvent(new Event('selectionchange'));
  });
}

beforeEach(() => {
  calls.length = 0;
  alreadyPresent = false;
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root.unmount());
  container.remove();
  vi.restoreAllMocks();
});

async function flush() {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
}

describe('what counts as a selectable term', () => {
  it('rejects a single character, which would bias common words', () => {
    expect(selectionIsUsableAsTerm('a')).toBe(false);
    expect(selectionIsUsableAsTerm('AI')).toBe(true);
  });

  it('rejects a pasted paragraph', () => {
    expect(selectionIsUsableAsTerm('word '.repeat(40))).toBe(false);
  });

  it('rejects punctuation and whitespace with no word in it', () => {
    expect(selectionIsUsableAsTerm('  ---  ')).toBe(false);
    expect(selectionIsUsableAsTerm('\n\n')).toBe(false);
  });

  it('collapses whitespace the way the backend does', () => {
    expect(normalizeSelection('  Northwind   Traders \n')).toBe('Northwind Traders');
  });
});

describe('adding a selected word from the transcript', () => {
  it('offers nothing until something usable is selected', async () => {
    await act(async () => root.render(<AddSelectionToVocabulary />));
    expect(container.textContent).toBe('');
    selectText('a');
    await flush();
    expect(container.textContent).toBe('');
  });

  it('adds the selected word and says it is not retroactive', async () => {
    await act(async () => root.render(<AddSelectionToVocabulary />));
    selectText('Northwind Traders');
    await flush();

    const button = container.querySelector<HTMLButtonElement>('button');
    expect(button?.textContent).toContain('Northwind Traders');
    await act(async () => button?.click());
    await flush();

    expect(calls.at(-1)).toEqual({
      command: 'add_custom_vocabulary_term',
      args: { term: 'Northwind Traders' },
    });
    expect(container.textContent).toContain('does not change words already transcribed');
  });

  it('says so when the term is already there rather than claiming a new add', async () => {
    alreadyPresent = true;
    await act(async () => root.render(<AddSelectionToVocabulary />));
    selectText('Contoso');
    await flush();
    await act(async () => container.querySelector('button')?.click());
    await flush();
    expect(container.textContent).toContain('already in your vocabulary');
  });
});
