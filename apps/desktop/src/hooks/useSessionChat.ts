import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useRef, useState } from 'react';

export interface ChatMessage {
  id: string;
  meetingId: string;
  role: 'user' | 'assistant';
  content: string;
  model?: string | null;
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
}

interface UseSessionChatReturn {
  messages: ChatMessage[];
  sending: boolean;
  send: (text: string) => Promise<void>;
  clearHistory: () => Promise<void>;
  reload: () => Promise<void>;
}

export function useSessionChat(meetingId: string | undefined): UseSessionChatReturn {
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [sending, setSending] = useState(false);
  const pendingAssistantIdRef = useRef<string | null>(null);

  const reload = useCallback(async () => {
    if (!meetingId) return;
    const rows = await invoke<ChatMessage[]>('list_chat_messages', { meetingId });
    setMessages(rows);
  }, [meetingId]);

  // Load history on mount / when meetingId changes.
  useEffect(() => {
    if (!meetingId) return;
    reload().catch(() => {});
  }, [meetingId, reload]);

  // Listen for AI responses.
  useEffect(() => {
    if (!meetingId) return;
    const unlisten = listen<ChatResponsePayload>('chat-response', (event) => {
      const { meetingId: respMid, messageId, content, error } = event.payload;
      if (respMid !== meetingId) return;

      setMessages((prev) => {
        // Remove the optimistic pending placeholder if present.
        const without = prev.filter((m) => !m.pending);
        if (error) {
          // Mark the last user message's error inline.
          return without
            .map((m) =>
              m.id === pendingAssistantIdRef.current ? { ...m, error: error, pending: false } : m
            )
            .concat({
              id: messageId,
              meetingId,
              role: 'assistant',
              content: '',
              createdAt: Date.now(),
              error,
              pending: false,
            });
        }
        return without.concat({
          id: messageId,
          meetingId,
          role: 'assistant',
          content,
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
  }, [meetingId]);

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
      } catch (err) {
        setSending(false);
        setMessages((prev) =>
          prev
            .filter((m) => m.id !== pendingId)
            .map((m) => (m.id === optimisticId ? { ...m, error: String(err) } : m))
        );
      }
    },
    [meetingId, sending]
  );

  const clearHistory = useCallback(async () => {
    if (!meetingId) return;
    await invoke('clear_chat_messages', { meetingId });
    setMessages([]);
  }, [meetingId]);

  return { messages, sending, send, clearHistory, reload };
}
