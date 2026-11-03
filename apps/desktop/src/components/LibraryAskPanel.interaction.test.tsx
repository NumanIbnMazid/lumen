// @vitest-environment happy-dom
/**
 * LUM-0059 — ask-across-meetings panel: dispatch, grounding states, and the
 * citation → meeting deep-link chain (`[S<n> MM:SS]` → `#lumen-xm-…` →
 * navigate to that snippet's meeting at the cited moment).
 */
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const invokeCalls: Array<{ cmd: string; args: unknown }> = [];
let nextAnswer: unknown = null;
let nextError: string | null = null;

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: unknown) => {
    invokeCalls.push({ cmd, args });
    if (nextError) return Promise.reject(new Error(nextError));
    return Promise.resolve(nextAnswer);
  }),
}));

vi.mock('@tauri-apps/plugin-log', () => ({ error: vi.fn(async () => {}) }));

import { LibraryAskPanel } from './LibraryAskPanel.js';

const ANSWER = {
  reply: '- The launch moved to Tuesday. [S1 04:12]',
  snippets: [
    {
      meeting_id: 'mA',
      meeting_title: 'Weekly sync',
      meeting_created_at: 1_700_000_000_000,
      start_ms: 240_000,
      end_ms: 300_000,
      text: 'the launch moved to tuesday',
    },
  ],
};

let host: HTMLDivElement;
let root: Root | null = null;
let lastLocation = '';

function LocationProbe() {
  const location = useLocation();
  lastLocation = `${location.pathname}${location.search}`;
  return null;
}

function render() {
  root = createRoot(host);
  act(() => {
    root?.render(
      <MemoryRouter>
        <LocationProbe />
        <Routes>
          <Route path="*" element={<LibraryAskPanel onClose={() => {}} />} />
        </Routes>
      </MemoryRouter>
    );
  });
}

async function askQuestion(text: string) {
  const input = document.querySelector('input') as HTMLInputElement;
  const setValue = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(input), 'value')?.set;
  await act(async () => {
    setValue?.call(input, text);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await act(async () => {
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    for (let i = 0; i < 8; i++) await Promise.resolve();
  });
}

beforeEach(() => {
  host = document.createElement('div');
  document.body.appendChild(host);
  invokeCalls.length = 0;
  nextAnswer = ANSWER;
  nextError = null;
  lastLocation = '';
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  host.remove();
  document.body.innerHTML = '';
});

describe('LibraryAskPanel', () => {
  it('dispatches ask_across_meetings with the trimmed query', async () => {
    render();
    await askQuestion('  what did we decide?  ');
    expect(invokeCalls).toEqual([
      { cmd: 'ask_across_meetings', args: { query: 'what did we decide?' } },
    ]);
  });

  it('renders a grounded answer with a clickable citation that deep-links the meeting', async () => {
    render();
    await askQuestion('launch?');
    expect(document.body.textContent).toContain('Grounded in 1 snippet');
    const link = document.querySelector('a[href="#lumen-xm-1-252000"]');
    expect(link).not.toBeNull();
    await act(async () => {
      (link as HTMLAnchorElement).click();
      for (let i = 0; i < 4; i++) await Promise.resolve();
    });
    expect(lastLocation).toBe('/sessions/mA/echo?t=252000');
  });

  it('shows the abstention state distinctly', async () => {
    nextAnswer = { reply: 'Not found in your meetings.', snippets: [] };
    render();
    await askQuestion('anything?');
    expect(document.body.textContent).toContain('No supported answer found');
  });

  it('shows the withheld state for unverified answers', async () => {
    nextAnswer = {
      reply:
        "I couldn't verify that answer against your meeting snippets, so I didn't show it. This does not necessarily mean the topic was absent. Try a more specific question.",
      snippets: ANSWER.snippets,
    };
    render();
    await askQuestion('anything?');
    expect(document.body.textContent).toContain('Answer withheld — could not verify');
  });

  it('a malformed IPC payload degrades to the error state, never a render crash', async () => {
    // Regression: the dev-browser mock returned null for unknown commands and
    // `answer.reply` on null took down the whole page via the error boundary.
    nextAnswer = null;
    render();
    await askQuestion('launch?');
    expect(document.querySelector('[role="alert"]')?.textContent).toContain('Ask library');
    // The panel is still alive and retryable.
    expect(document.querySelector('input')).not.toBeNull();
  });

  it('surfaces provider errors with a role=alert and allows retry', async () => {
    nextError = 'AI Assistant network error: offline';
    render();
    await askQuestion('launch?');
    expect(document.querySelector('[role="alert"]')?.textContent).toContain(
      'Check your connection'
    );
    expect(document.body.textContent).not.toContain('AI Assistant network error: offline');
    nextError = null;
    await askQuestion('launch?');
    expect(document.body.textContent).toContain('Grounded in 1 snippet');
  });
});

it('keeps private provider failure content out of the inline report while preserving the question for retry', async () => {
  nextError = 'network unavailable SYNTHETIC_PRIVATE_ASK_CONTENT';
  render();
  await askQuestion('Synthetic question');
  expect(document.querySelector('input')?.value).toBe('Synthetic question');
  expect(document.querySelector('[role="alert"]')?.textContent).toContain('Ask library');
  expect(document.querySelector('[role="alert"]')?.textContent).not.toContain(
    'SYNTHETIC_PRIVATE_ASK_CONTENT'
  );
  expect(document.querySelector('[role="alert"] pre')?.textContent).toContain('Reference:');
});
