// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const answer = 'The rollout remains paused pending the checksum fix. [00:42]';
const writeText = vi.fn(async () => undefined);
const addNote = vi.fn(async () => ({ id: 'note-1' }));
const send = vi.fn(async () => undefined);

vi.mock('../hooks/useSessionChat.js', () => ({
  useSessionChat: () => ({
    messages: [
      { id: 'q1', role: 'user', content: 'What is the rollout status?', createdAt: 1 },
      { id: 'a1', role: 'assistant', content: answer, createdAt: 2 },
    ],
    sending: false,
    send,
    clearHistory: vi.fn(async () => undefined),
  }),
}));

vi.mock('../hooks/useMargins.js', () => ({
  useMargins: () => ({ addNote }),
}));

import { SessionAssistant } from './SessionAssistant.js';

let container: HTMLDivElement;
let root: Root;

function button(label: string): HTMLButtonElement {
  const match = [...container.querySelectorAll('button')].find(
    (candidate) => candidate.textContent?.trim() === label
  );
  if (!(match instanceof HTMLButtonElement)) throw new Error(`Button not found: ${label}`);
  return match;
}

beforeEach(() => {
  const stored = new Map<string, string>();
  vi.stubGlobal('localStorage', {
    getItem: (key: string) => stored.get(key) ?? null,
    setItem: (key: string, value: string) => stored.set(key, value),
    removeItem: (key: string) => stored.delete(key),
    clear: () => stored.clear(),
    key: (index: number) => [...stored.keys()][index] ?? null,
    get length() {
      return stored.size;
    },
  } satisfies Storage);
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
  vi.clearAllMocks();
  Object.defineProperty(navigator, 'clipboard', {
    configurable: true,
    value: { writeText },
  });
  Element.prototype.scrollIntoView = vi.fn();
});

afterEach(() => {
  act(() => root.unmount());
  container.remove();
  vi.unstubAllGlobals();
});

describe('SessionAssistant answer actions', () => {
  it('copies, saves, and opens transcript evidence for a grounded answer', async () => {
    const onJumpToTranscript = vi.fn();
    await act(async () => {
      root.render(
        <SessionAssistant
          meetingId="meeting-1"
          isLive={false}
          onClose={() => undefined}
          onJumpToTranscript={onJumpToTranscript}
        />
      );
    });

    expect(container.textContent).toContain('Grounded in this meeting');
    const evidence = container.querySelector('a[href="#lumen-evidence-42000"]');
    expect(evidence).toBeInstanceOf(HTMLAnchorElement);

    await act(async () => {
      button('Copy answer').click();
      await Promise.resolve();
    });
    expect(writeText).toHaveBeenCalledWith(answer);
    expect(container.textContent).toContain('Copied');

    await act(async () => {
      button('Save to notes').click();
      await Promise.resolve();
    });
    expect(addNote).toHaveBeenCalledWith(`Assistant answer\n\n${answer}`, 0);
    expect(container.textContent).toContain('Saved as a private note');

    await act(async () => {
      (evidence as HTMLAnchorElement).click();
    });
    expect(onJumpToTranscript).toHaveBeenCalledWith(42_000);

    await act(async () => {
      button('Unsupported').click();
    });
    expect(button('Unsupported').getAttribute('aria-pressed')).toBe('true');
    expect(localStorage.getItem('lumen:assistant-feedback:a1')).toBe('unsupported');
  });
});
