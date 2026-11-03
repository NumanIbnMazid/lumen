import { invoke } from '@tauri-apps/api/core';
// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { type ChatMessage, assistantErrorMessage, useSessionChat } from './useSessionChat.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const eventHandlers = new Map<string, Set<(event: { payload: unknown }) => void>>();
let listRows: ChatMessage[] = [];
let listFailure: unknown = null;
let sendFailure: unknown = null;

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string) => {
    if (cmd === 'list_chat_messages') {
      return listFailure ? Promise.reject(listFailure) : Promise.resolve(listRows);
    }
    if (cmd === 'send_chat_message') {
      return sendFailure ? Promise.reject(sendFailure) : Promise.resolve('user-msg-persisted');
    }
    if (cmd === 'clear_chat_messages') return Promise.resolve(undefined);
    return Promise.resolve(undefined);
  }),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((event: string, handler: (event: { payload: unknown }) => void) => {
    const set = eventHandlers.get(event) ?? new Set<(event: { payload: unknown }) => void>();
    set.add(handler);
    eventHandlers.set(event, set);
    return Promise.resolve(() => {
      eventHandlers.get(event)?.delete(handler);
    });
  }),
}));

function fireChatResponse(payload: Record<string, unknown>) {
  for (const h of eventHandlers.get('chat-response') ?? []) h({ payload });
}

// Harness exposes the latest hook return so tests can drive it.
let api: ReturnType<typeof useSessionChat> | null = null;
function Harness({ meetingId }: { meetingId?: string }) {
  api = useSessionChat(meetingId);
  return null;
}

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  vi.useFakeTimers();
  eventHandlers.clear();
  listRows = [];
  listFailure = null;
  sendFailure = null;
  api = null;
  container = document.createElement('div');
  root = createRoot(container);
});

afterEach(() => {
  act(() => root.unmount());
  vi.useRealTimers();
  vi.clearAllMocks();
});

// Flush pending microtasks (Tauri invoke Promises) without advancing timers.
async function flush() {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
}

describe('useSessionChat response fail-safe', () => {
  it('maps backend failures to actionable copy without exposing transport payloads', () => {
    expect(assistantErrorMessage('chat http 401 Unauthorized: {"error":"unauthorized"}')).toBe(
      'Sign in to Lumen, refresh your plan in Settings → Storage & backup, then retry.'
    );
    expect(
      assistantErrorMessage('PERSONAL_AI: OpenAI request failed (HTTP 401). Check your API key.')
    ).toContain('API key');
    expect(
      assistantErrorMessage('PERSONAL_AI: Claude Code was not found. Install the official CLI.')
    ).toContain('official Claude Code CLI');
    expect(assistantErrorMessage('connection refused')).toContain('Check your connection');
    expect(assistantErrorMessage('provider exploded: internal stack')).not.toContain('stack');
    expect(assistantErrorMessage('provider exploded: internal stack')).toContain('AI provider');
    expect(assistantErrorMessage('malformed response parse failed')).toContain(
      'answer it could not verify'
    );
    expect(assistantErrorMessage('malformed response parse failed')).not.toContain('AI provider');
  });

  it('recovers the panel if no chat-response arrives within the timeout', async () => {
    await act(async () => {
      root.render(<Harness meetingId="m1" />);
    });
    await flush();

    await act(async () => {
      void api?.send('hello?');
    });
    await flush();
    expect(api?.sending).toBe(true); // "Thinking…" while awaiting the event

    // No chat-response fires — the fail-safe must un-stick the panel.
    await act(async () => {
      vi.advanceTimersByTime(90_000);
    });
    await flush();

    expect(api?.sending).toBe(false);
    const erroredAssistant = api?.messages.find((m) => m.role === 'assistant' && m.error);
    expect(erroredAssistant?.error).toMatch(/didn.t respond/i);
    expect(api?.messages.some((m) => m.pending)).toBe(false);
  });

  it('surfaces an immediate send failure as an assistant error message', async () => {
    sendFailure = new Error('connection refused');
    await act(async () => {
      root.render(<Harness meetingId="m1" />);
    });
    await flush();

    await act(async () => {
      await api?.send('Can you find the owner?');
    });
    await flush();

    expect(api?.messages.find((message) => message.role === 'user')?.content).toBe(
      'Can you find the owner?'
    );
    const error = api?.messages.find((message) => message.role === 'assistant')?.error;
    expect(error).toContain('Check your connection');
    expect(api?.sending).toBe(false);
  });

  it('exposes history load failures and clears them after a successful retry', async () => {
    listFailure = new Error('network offline');
    await act(async () => {
      root.render(<Harness meetingId="m1" />);
    });
    await flush();
    expect(api?.historyLoading).toBe(false);
    expect(api?.historyError).toContain('Check your connection');

    listFailure = null;
    listRows = [{ id: 'q1', meetingId: 'm1', role: 'user', content: 'restored', createdAt: 1 }];
    await act(async () => {
      await api?.reload();
    });
    expect(api?.historyError).toBeNull();
    expect(api?.messages[0]?.content).toBe('restored');
  });

  it('clears the timeout when a chat-response arrives (no false timeout error)', async () => {
    await act(async () => {
      root.render(<Harness meetingId="m1" />);
    });
    await flush();

    await act(async () => {
      void api?.send('question');
    });
    await flush();

    await act(async () => {
      fireChatResponse({ meetingId: 'm1', messageId: 'a1', content: 'the answer' });
    });
    await flush();

    expect(api?.sending).toBe(false);
    expect(api?.messages.find((m) => m.id === 'a1')?.content).toBe('the answer');

    // Advancing past the timeout must NOT re-error a turn that already resolved.
    await act(async () => {
      vi.advanceTimersByTime(90_000);
    });
    await flush();
    expect(api?.messages.some((m) => m.error)).toBe(false);
  });

  it('resets the conversation + in-flight state on session switch', async () => {
    listRows = [{ id: 'A1', meetingId: 'm1', role: 'user', content: 'from A', createdAt: 1 }];
    await act(async () => {
      root.render(<Harness meetingId="m1" />);
    });
    await flush();
    expect(api?.messages.map((m) => m.content)).toEqual(['from A']);

    // Switch to another session — A's chat must not bleed into B.
    listRows = [{ id: 'B1', meetingId: 'm2', role: 'user', content: 'from B', createdAt: 2 }];
    await act(async () => {
      root.render(<Harness meetingId="m2" />);
    });
    await flush();
    expect(api?.messages.map((m) => m.content)).toEqual(['from B']);
    expect(api?.sending).toBe(false);
  });

  it('stops a pending answer and signals native cancellation', async () => {
    await act(async () => {
      root.render(<Harness meetingId="m1" />);
    });
    await flush();
    await act(async () => {
      void api?.send('slow question');
    });
    await flush();
    expect(api?.sending).toBe(true);

    await act(async () => {
      await api?.stop();
    });
    expect(api?.sending).toBe(false);
    expect(api?.messages.some((message) => message.pending)).toBe(false);
    expect(vi.mocked(invoke)).toHaveBeenCalledWith('cancel_chat_response', { meetingId: 'm1' });
  });
});

it('preserves quota-envelope plan guidance without exposing unknown reason text', () => {
  expect(assistantErrorMessage('quota_blocked: {"reason":"credits_exhausted"}')).toContain(
    'used all AI credits'
  );
  const unknown = assistantErrorMessage('quota_blocked: {"reason":"SYNTHETIC_PRIVATE_QUOTA"}');
  expect(unknown).toContain('current plan');
  expect(unknown).not.toContain('SYNTHETIC_PRIVATE_QUOTA');
});
