import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useRef, useState } from 'react';
import { describeQuotaBlockedError, redactSensitive } from '../lib/userFacingError.js';

export interface ChatMessage {
  id: string;
  meetingId: string;
  role: 'user' | 'assistant';
  content: string;
  model?: string | null;
  outcome?: 'supported' | 'not_in_capture' | 'verification_failed' | 'service_failed' | null;
  createdAt: number;
  /** Transient — true while awaiting the assistant reply for this turn. */
  pending?: boolean;
  /** Transient — error from the last send attempt. */
  error?: string | null;
}

interface ChatResponsePayload {
  meetingId: string;
  messageId: string;
  content: string;
  error?: string | null;
  outcome?: ChatMessage['outcome'];
}

/**
 * Fail-safe: if a `send_chat_message` RPC resolves but the follow-up `chat-response`
 * event never arrives (provider error after the RPC returns, dropped event, app
 * backgrounded), the panel would otherwise spin "Thinking…" forever with no error and
 * no way to retry. Recover the UI after this long instead.
 */
const CHAT_RESPONSE_TIMEOUT_MS = 90_000;

export function assistantErrorMessage(reason: unknown): string {
  const quota = describeQuotaBlockedError(reason);
  if (quota) return quota.userMessage;

  const raw = reason instanceof Error ? reason.message : String(reason ?? '');
  // Native personal transports only attach this marker to sanitized setup errors.
  if (raw.startsWith('PERSONAL_AI: ')) return redactSensitive(raw.slice('PERSONAL_AI: '.length));
  const lower = raw.toLowerCase();
  if (lower.includes('401') || lower.includes('unauthorized') || lower.includes('not signed in')) {
    return 'Sign in to Lumen, refresh your plan in Settings → Storage & backup, then retry.';
  }
  if (
    lower.includes('network') ||
    lower.includes('offline') ||
    lower.includes('connection') ||
    lower.includes('fetch')
  ) {
    return 'The Assistant could not reach Lumen Cloud. Check your connection and retry.';
  }
  if (lower.includes('timeout') || lower.includes('timed out')) {
    return 'The Assistant did not respond in time. Retry the same question.';
  }
  if (lower.includes('cancel')) {
    return 'The answer was cancelled before it finished. Retry when you are ready.';
  }
  if (
    lower.includes('invalid response') ||
    lower.includes('malformed') ||
    lower.includes('parse') ||
    lower.includes('invalid json') ||
    lower.includes('did not include transcript evidence') ||
    lower.includes('uncited')
  ) {
    return 'Lumen received an answer it could not verify, so it was not shown. Try a narrower question; if it repeats, switch the Assistant model in Settings.';
  }
  if (
    lower.includes('provider') ||
    lower.includes('gateway') ||
    lower.includes('upstream') ||
    lower.includes('model') ||
    /http 5\d\d/.test(lower)
  ) {
    return 'The AI provider could not complete this answer. Retry once; if it continues, switch the Assistant model in Settings.';
  }
  return 'The Assistant could not complete this answer. Retry, or open Help → Diagnostics if it continues.';
}

interface UseSessionChatReturn {
  messages: ChatMessage[];
  sending: boolean;
  historyLoading: boolean;
  historyError: string | null;
  send: (text: string) => Promise<void>;
  clearHistory: () => Promise<void>;
  stop: () => Promise<void>;
  reload: () => Promise<void>;
}

export function useSessionChat(meetingId: string | undefined): UseSessionChatReturn {
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [sending, setSending] = useState(false);
  const [historyLoading, setHistoryLoading] = useState(false);
  const [historyError, setHistoryError] = useState<string | null>(null);
  const pendingAssistantIdRef = useRef<string | null>(null);
  const responseTimeoutRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const clearResponseTimeout = useCallback(() => {
    if (responseTimeoutRef.current !== null) {
      clearTimeout(responseTimeoutRef.current);
      responseTimeoutRef.current = null;
    }
  }, []);

  const reload = useCallback(async () => {
    if (!meetingId) return;
    setHistoryLoading(true);
    setHistoryError(null);
    try {
      const rows = await invoke<ChatMessage[]>('list_chat_messages', { meetingId });
      setMessages(rows);
    } catch (reason) {
      setMessages([]);
      setHistoryError(assistantErrorMessage(reason));
    } finally {
      setHistoryLoading(false);
    }
  }, [meetingId]);

  // Load history on mount / when meetingId changes. Clear the prior session's
  // conversation + in-flight state FIRST: the panel is reused in place (not
  // remounted) across sessions, so without this a slow/failed history fetch or an
  // unfinished send would bleed session A's chat (or a stuck "Thinking…") into B.
  useEffect(() => {
    if (!meetingId) return;
    setMessages([]);
    setSending(false);
    setHistoryError(null);
    pendingAssistantIdRef.current = null;
    clearResponseTimeout();
    void reload();
    return () => clearResponseTimeout();
  }, [meetingId, reload, clearResponseTimeout]);

  // Listen for AI responses.
  useEffect(() => {
    if (!meetingId) return;
    const unlisten = listen<ChatResponsePayload>('chat-response', (event) => {
      const { meetingId: respMid, messageId, content, error, outcome } = event.payload;
      if (respMid !== meetingId) return;
      clearResponseTimeout();

      setMessages((prev) => {
        // Remove the optimistic pending placeholder if present.
        const without = prev.filter((m) => !m.pending);
        if (error) {
          const safeError = assistantErrorMessage(error);
          // Mark the last user message's error inline.
          return without
            .map((m) =>
              m.id === pendingAssistantIdRef.current
                ? { ...m, error: safeError, pending: false }
                : m
            )
            .concat({
              id: messageId,
              meetingId,
              role: 'assistant',
              content: '',
              createdAt: Date.now(),
              error: safeError,
              outcome: outcome ?? 'service_failed',
              pending: false,
            });
        }
        return without.concat({
          id: messageId,
          meetingId,
          role: 'assistant',
          content,
          outcome: outcome ?? null,
          createdAt: Date.now(),
          pending: false,
        });
      });
      pendingAssistantIdRef.current = null;
      setSending(false);
    });
    return () => {
      unlisten.then((fn) => fn()).catch(() => {});
    };
  }, [meetingId, clearResponseTimeout]);

  const send = useCallback(
    async (text: string) => {
      if (!meetingId || !text.trim() || sending) return;
      setSending(true);

      // Optimistic user message.
      const optimisticId = `opt-${Date.now()}`;
      const userMsg: ChatMessage = {
        id: optimisticId,
        meetingId,
        role: 'user',
        content: text.trim(),
        createdAt: Date.now(),
      };
      // Optimistic pending assistant placeholder.
      const pendingId = `pend-${Date.now()}`;
      pendingAssistantIdRef.current = pendingId;
      const pendingMsg: ChatMessage = {
        id: pendingId,
        meetingId,
        role: 'assistant',
        content: '',
        createdAt: Date.now(),
        pending: true,
      };
      setMessages((prev) => [...prev, userMsg, pendingMsg]);

      try {
        const userMsgId = await invoke<string>('send_chat_message', {
          meetingId,
          content: text.trim(),
        });
        // Replace optimistic id with the persisted id from Rust.
        setMessages((prev) =>
          prev.map((m) => (m.id === optimisticId ? { ...m, id: userMsgId } : m))
        );
        // The RPC only enqueues the request; the reply arrives via `chat-response`.
        // Arm a fail-safe so a dropped/never-arriving event can't lock the panel.
        clearResponseTimeout();
        responseTimeoutRef.current = setTimeout(() => {
          responseTimeoutRef.current = null;
          pendingAssistantIdRef.current = null;
          setSending(false);
          setMessages((prev) =>
            prev.map((m) =>
              m.pending
                ? {
                    ...m,
                    pending: false,
                    error: 'The assistant didn’t respond in time. Please try again.',
                  }
                : m
            )
          );
        }, CHAT_RESPONSE_TIMEOUT_MS);
      } catch (err) {
        console.warn('Assistant request failed', err);
        clearResponseTimeout();
        setSending(false);
        const safeError = assistantErrorMessage(err);
        setMessages((prev) => [
          ...prev.filter((m) => m.id !== pendingId),
          {
            id: `error-${Date.now()}`,
            meetingId,
            role: 'assistant',
            content: '',
            createdAt: Date.now(),
            error: safeError,
            pending: false,
          },
        ]);
      }
    },
    [meetingId, sending, clearResponseTimeout]
  );

  const clearHistory = useCallback(async () => {
    if (!meetingId) return;
    await invoke('clear_chat_messages', { meetingId });
    setMessages([]);
  }, [meetingId]);

  const stop = useCallback(async () => {
    if (!meetingId || !sending) return;
    clearResponseTimeout();
    pendingAssistantIdRef.current = null;
    setSending(false);
    setMessages((previous) => previous.filter((message) => !message.pending));
    try {
      await invoke('cancel_chat_response', { meetingId });
    } catch {
      // The UI still stops immediately if the native cancellation signal fails.
    }
  }, [meetingId, sending, clearResponseTimeout]);

  return {
    messages,
    sending,
    historyLoading,
    historyError,
    send,
    clearHistory,
    stop,
    reload,
  };
}
