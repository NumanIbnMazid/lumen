// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const answer = 'The rollout remains paused pending the checksum fix. [00:42]';
const writeText = vi.fn(async () => undefined);
const addNote = vi.fn(async () => ({ id: 'note-1' }));
const send = vi.fn(async () => undefined);
let chatMessages = [
  { id: 'q1', role: 'user' as const, content: 'What is the rollout status?', createdAt: 1 },
  { id: 'a1', role: 'assistant' as const, content: answer, createdAt: 2 },
];

vi.mock('../hooks/useSessionChat.js', () => ({
  useSessionChat: () => ({
    messages: chatMessages,
    sending: false,
    historyLoading: false,
    historyError: null,
    send,
    clearHistory: vi.fn(async () => undefined),
    stop: vi.fn(async () => undefined),
    reload: vi.fn(async () => undefined),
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
  chatMessages = [
    { id: 'q1', role: 'user', content: 'What is the rollout status?', createdAt: 1 },
    { id: 'a1', role: 'assistant', content: answer, createdAt: 2 },
  ];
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

    expect(container.textContent).toContain('1 transcript source');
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
      button('Needs work').click();
    });
    await act(async () => {
      button('Unsupported').click();
    });
    expect(button('Unsupported').getAttribute('aria-pressed')).toBe('true');
    expect(localStorage.getItem('lumen:assistant-feedback:a1')).toBe('unsupported');
  });

  it('explains a verification failure and lets the user retry or edit the question', async () => {
    chatMessages = [
      { id: 'q2', role: 'user', content: 'Which decisions are unresolved?', createdAt: 1 },
      {
        id: 'a2',
        role: 'assistant',
        content:
          "I couldn't verify that answer against this meeting's transcript, so I didn't show it.",
        createdAt: 2,
      },
    ];
    await act(async () => {
      root.render(
        <SessionAssistant meetingId="meeting-1" isLive={false} onClose={() => undefined} />
      );
    });

    expect(container.textContent).toContain("I couldn't verify an answer");
    expect(container.textContent).toContain('not proof that the topic was absent');
    expect(container.textContent).toContain('Answer withheld for verification');

    await act(async () => button('Retry with evidence').click());
    expect(send).toHaveBeenCalledWith('Which decisions are unresolved?');

    await act(async () => button('Edit question').click());
    const composer = container.querySelector('textarea');
    expect(composer).toBeInstanceOf(HTMLTextAreaElement);
    expect((composer as HTMLTextAreaElement).value).toBe('Which decisions are unresolved?');
  });

  it('makes an interrupted persisted question recoverable after reopening', async () => {
    chatMessages = [
      { id: 'q3', role: 'user', content: 'Who owns the production test?', createdAt: 1 },
    ];
    await act(async () => {
      root.render(
        <SessionAssistant meetingId="meeting-1" isLive={false} onClose={() => undefined} />
      );
    });

    expect(container.textContent).toContain('The previous answer was interrupted');
    await act(async () => button('Retry interrupted question').click());
    expect(send).toHaveBeenCalledWith('Who owns the production test?');
  });
});

it.each([true, false])(
  'shows connection controls once beside the composer (empty: %s)',
  async (empty) => {
    if (empty) chatMessages = [];
    await act(async () =>
      root.render(
        <SessionAssistant
          meetingId="synthetic-meeting"
          isLive={false}
          onClose={() => {}}
          connectionControls={<span data-connection>Connection and model</span>}
        />
      )
    );
    expect(container.querySelectorAll('[data-connection]')).toHaveLength(1);
    expect(container.querySelector('footer [data-connection]')).not.toBeNull();
    if (empty) expect(container.textContent).toContain('Meeting-grounded workspace');
  }
);
