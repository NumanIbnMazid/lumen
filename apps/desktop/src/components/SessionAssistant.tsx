/**
 * SessionAssistant — slide-in AI chat panel for a meeting session.
 *
 * Displays a conversational interface grounded exclusively in the session
 * transcript. Shows a live badge when the session is recording, and a
 * scope notice reminding users that only this session's transcript is in context.
 *
 * Assistant replies are rendered as Markdown using `marked`.
 */
import { marked } from 'marked';
import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { type ChatMessage, useSessionChat } from '../hooks/useSessionChat.js';
import { APP_NAME } from '../lib/brand.js';

marked.use({ breaks: true });

const QUICK_QUESTIONS_LIVE = [
  'Summarise what I missed',
  "What's been decided so far?",
  'What are the open questions?',
  'Catch me up in 3 bullet points',
];

const QUICK_QUESTIONS_ENDED = [
  'What are the key takeaways?',
  'What action items were discussed?',
  'Draft a follow-up email',
  'What decisions were made?',
];

interface Props {
  meetingId: string;
  isLive: boolean;
  onClose: () => void;
}

function TypingDots() {
  return (
    <span className="inline-flex items-center gap-0.5 py-0.5">
      {[0, 1, 2].map((i) => (
        <span key={i} className="lumen-spinner-dot" style={{ animationDelay: `${i * 150}ms` }} />
      ))}
    </span>
  );
}

const MarkdownContent = memo(function MarkdownContent({ content }: { content: string }) {
  const html = useMemo(() => {
    try {
      const result = marked.parse(content);
      return typeof result === 'string' ? result : content;
    } catch {
      return content;
    }
  }, [content]);
  return (
    <div
      className="lumen-md"
      // biome-ignore lint/security/noDangerouslySetInnerHtml: AI output rendered locally in desktop app
      dangerouslySetInnerHTML={{ __html: html }}
    />
  );
});

const MessageBubble = memo(function MessageBubble({ msg }: { msg: ChatMessage }) {
  const isUser = msg.role === 'user';

  if (msg.pending) {
    return (
      <div className="flex justify-start">
        <div
          className="max-w-[88%] rounded-2xl rounded-tl-md px-4 py-3 text-sm"
          style={{
            backgroundColor: 'var(--lumen-glass-fill)',
            border: '1px solid var(--lumen-glass-border)',
            color: 'var(--lumen-text-secondary)',
          }}
        >
          <TypingDots />
        </div>
      </div>
    );
  }

  if (msg.error && !msg.content) {
    return (
      <div className="flex justify-start">
        <div
          className="max-w-[88%] rounded-2xl rounded-tl-md px-4 py-3 text-sm"
          style={{
            backgroundColor: 'var(--lumen-status-warn-bg)',
            border: '1px solid var(--lumen-status-warn-border)',
            color: 'var(--lumen-status-warn-text)',
          }}
        >
          {msg.error}
        </div>
      </div>
    );
  }

  return (
    <div className={`flex ${isUser ? 'justify-end' : 'justify-start'}`}>
      <div
        className={`max-w-[88%] rounded-2xl px-4 py-3 text-sm leading-relaxed ${
          isUser ? 'rounded-tr-md' : 'rounded-tl-md'
        }`}
        style={
          isUser
            ? {
                background:
                  'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via))',
                color: '#fff',
              }
            : {
                backgroundColor: 'var(--lumen-glass-fill)',
                border: '1px solid var(--lumen-glass-border)',
                color: 'var(--lumen-text-primary)',
              }
        }
      >
        {isUser ? (
          <span className="whitespace-pre-wrap">{msg.content}</span>
        ) : (
          <MarkdownContent content={msg.content} />
        )}
      </div>
    </div>
  );
});

export function SessionAssistant({ meetingId, isLive, onClose }: Props) {
  const { messages, sending, send, clearHistory } = useSessionChat(meetingId);
  const [inputValue, setInputValue] = useState('');
  const messagesEndRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const [showClearConfirm, setShowClearConfirm] = useState(false);

  // Auto-scroll to newest message. `messages` is the trigger, not used in the body.
  // biome-ignore lint/correctness/useExhaustiveDependencies: intentional scroll trigger
  useEffect(() => {
    messagesEndRef.current?.scrollIntoView({ behavior: 'smooth' });
  }, [messages]);

  const handleSend = useCallback(async () => {
    const text = inputValue.trim();
    if (!text || sending) return;
    setInputValue('');
    // Reset textarea height
    if (inputRef.current) inputRef.current.style.height = 'auto';
    await send(text);
  }, [inputValue, sending, send]);

  const handleKeyDown = useCallback(
    (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
      if (e.key === 'Enter' && !e.shiftKey) {
        e.preventDefault();
        void handleSend();
      }
    },
    [handleSend]
  );

  const handleQuickQuestion = useCallback(
    (q: string) => {
      if (sending) return;
      void send(q);
    },
    [sending, send]
  );

  const isEmpty = messages.length === 0;

  return (
    <div
      className="flex flex-col h-full"
      style={{
        backgroundColor: 'var(--lumen-sidebar-fill)',
      }}
    >
      {/* Header */}
      <div
        className="flex items-center justify-between px-4 py-3.5 flex-shrink-0"
        style={{
          borderBottom: '1px solid var(--lumen-glass-border)',
          background: 'var(--lumen-glass-fill)',
          borderRadius: '16px 16px 0 0',
        }}
      >
        <div className="flex items-center gap-2">
          {/* Bot icon */}
          <div
            className="flex h-7 w-7 flex-shrink-0 items-center justify-center rounded-xl"
            style={{
              background:
                'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via))',
            }}
          >
            <svg
              width="14"
              height="14"
              viewBox="0 0 14 14"
              fill="none"
              stroke="white"
              strokeWidth="1.6"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
            >
              <path d="M2 10C2 11 2.8 11.8 3.8 11.8H11L13 14V4C13 3 12.2 2.2 11.2 2.2h-7.4C2.8 2.2 2 3 2 4V10z" />
              <circle cx="5.5" cy="7" r="0.7" fill="white" stroke="none" />
              <circle cx="7.5" cy="7" r="0.7" fill="white" stroke="none" />
              <circle cx="9.5" cy="7" r="0.7" fill="white" stroke="none" />
            </svg>
          </div>
          <div className="flex flex-col">
            <div className="flex items-center gap-1.5">
              <span
                className="text-sm font-semibold"
                style={{ color: 'var(--lumen-text-primary)' }}
              >
                AI Assistant
              </span>
              {isLive && (
                <span className="lumen-pill-live text-[10px] px-1.5 py-0.5 rounded-full">Live</span>
              )}
            </div>
            <span className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
              Scoped to this session
            </span>
          </div>
        </div>
        <div className="flex items-center gap-1">
          {messages.length > 0 && (
            <button
              type="button"
              title="Clear chat history"
              className="lumen-interactive-hover rounded-lg px-2 py-1 text-xs"
              style={{ color: 'var(--lumen-text-muted)' }}
              onClick={() => setShowClearConfirm(true)}
            >
              Clear
            </button>
          )}
          <button
            type="button"
            title="Close AI Assistant"
            aria-label="Close AI Assistant"
            className="lumen-interactive-hover rounded-lg p-1.5"
            style={{ color: 'var(--lumen-text-muted)' }}
            onClick={onClose}
          >
            <svg
              width="14"
              height="14"
              viewBox="0 0 14 14"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.8"
              strokeLinecap="round"
              aria-hidden="true"
            >
              <path d="M1 1l12 12M13 1L1 13" />
            </svg>
          </button>
        </div>
      </div>

      {/* Clear confirm */}
      {showClearConfirm && (
        <div
          className="mx-3 my-2 rounded-2xl px-3 py-2.5 flex items-center justify-between gap-3 text-sm flex-shrink-0"
          style={{
            backgroundColor: 'var(--lumen-status-warn-bg)',
            border: '1px solid var(--lumen-status-warn-border)',
            color: 'var(--lumen-status-warn-text)',
          }}
        >
          <span>Clear all chat history?</span>
          <div className="flex gap-2">
            <button
              type="button"
              className="lumen-interactive-hover rounded-lg px-2 py-0.5 text-xs"
              onClick={() => setShowClearConfirm(false)}
            >
              Cancel
            </button>
            <button
              type="button"
              className="lumen-danger-hover rounded-lg px-2 py-0.5 text-xs font-medium"
              onClick={() => {
                void clearHistory();
                setShowClearConfirm(false);
              }}
            >
              Clear
            </button>
          </div>
        </div>
      )}

      {/* Messages */}
      <div className="flex-1 overflow-y-auto px-4 py-4 flex flex-col gap-3 min-h-0">
        {isEmpty ? (
          /* Welcome state */
          <div className="flex flex-col gap-3 pt-1">
            <div
              className="rounded-2xl rounded-tl-md px-4 py-3.5 text-sm leading-relaxed"
              style={{
                backgroundColor: 'var(--lumen-glass-fill)',
                border: '1px solid var(--lumen-glass-border)',
                color: 'var(--lumen-text-primary)',
              }}
            >
              {isLive ? (
                <>
                  <p className="mb-1 font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
                    I&apos;m {APP_NAME}, your AI assistant for live meetings.
                  </p>
                  <p style={{ color: 'var(--lumen-text-secondary)' }}>
                    Since you&apos;re in a meeting, I keep answers short and scannable — think of me
                    as a knowledgeable colleague sitting next to you who can instantly pull up the
                    key details you need.
                  </p>
                  <p className="mt-2" style={{ color: 'var(--lumen-text-secondary)' }}>
                    What can I help you with from this meeting?
                  </p>
                </>
              ) : (
                <>
                  <p className="mb-1 font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
                    I&apos;m {APP_NAME}, your meeting assistant.
                  </p>
                  <p style={{ color: 'var(--lumen-text-secondary)' }}>
                    Ask me anything about this session — I can summarise key points, find what was
                    discussed on a specific topic, or help you draft follow-ups. My answers are
                    grounded only in this session&apos;s transcript.
                  </p>
                </>
              )}
            </div>

            {/* Scope notice */}
            <div
              className="flex items-start gap-2 rounded-xl px-3 py-2.5 text-xs"
              style={{
                backgroundColor: 'var(--lumen-status-info-bg)',
                border: '1px solid var(--lumen-status-info-border)',
                color: 'var(--lumen-status-info-text)',
              }}
            >
              <svg
                className="mt-px flex-shrink-0"
                width="12"
                height="12"
                viewBox="0 0 12 12"
                fill="currentColor"
                aria-hidden="true"
              >
                <circle cx="6" cy="6" r="5.5" stroke="currentColor" strokeWidth="1" fill="none" />
                <rect x="5.25" y="5" width="1.5" height="4.5" rx="0.75" />
                <circle cx="6" cy="3.5" r="0.75" />
              </svg>
              <span>
                {isLive
                  ? 'Answers are based on the transcript captured so far in this live session.'
                  : 'Answers are limited to this session only — previous sessions are not in context.'}
              </span>
            </div>

            {/* Quick questions */}
            <div className="flex flex-col gap-1.5 mt-1">
              <p className="text-xs font-medium" style={{ color: 'var(--lumen-text-muted)' }}>
                Try asking:
              </p>
              {(isLive ? QUICK_QUESTIONS_LIVE : QUICK_QUESTIONS_ENDED).map((q) => (
                <button
                  key={q}
                  type="button"
                  className="lumen-interactive-hover text-left rounded-xl px-3 py-2.5 text-sm transition-colors"
                  style={{
                    color: 'var(--lumen-text-secondary)',
                    border: '1px solid var(--lumen-glass-border)',
                    backgroundColor: 'var(--lumen-glass-fill)',
                  }}
                  onClick={() => handleQuickQuestion(q)}
                >
                  {q}
                </button>
              ))}
            </div>
          </div>
        ) : (
          /* Conversation */
          messages.map((msg) => <MessageBubble key={msg.id} msg={msg} />)
        )}
        <div ref={messagesEndRef} />
      </div>

      {/* Input */}
      <div
        className="px-3 py-3 flex-shrink-0"
        style={{ borderTop: '1px solid var(--lumen-glass-border)' }}
      >
        <div
          className="flex items-end gap-2 rounded-2xl px-3 py-2.5"
          style={{
            backgroundColor: 'var(--lumen-input-fill)',
            border: '1px solid var(--lumen-input-border)',
          }}
        >
          <textarea
            ref={inputRef}
            rows={1}
            className="flex-1 resize-none bg-transparent text-sm outline-none placeholder:opacity-50 min-h-[20px] max-h-[120px]"
            style={{
              color: 'var(--lumen-text-primary)',
              lineHeight: '1.5',
            }}
            placeholder={sending ? 'Thinking…' : 'Ask about this meeting…'}
            value={inputValue}
            disabled={sending}
            onChange={(e) => {
              setInputValue(e.target.value);
              e.target.style.height = 'auto';
              e.target.style.height = `${e.target.scrollHeight}px`;
            }}
            onKeyDown={handleKeyDown}
          />
          <button
            type="button"
            disabled={!inputValue.trim() || sending}
            onClick={() => void handleSend()}
            className="flex-shrink-0 rounded-xl p-1.5 transition-all"
            style={{
              background:
                !inputValue.trim() || sending
                  ? 'var(--lumen-hover-surface)'
                  : 'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via))',
              color: !inputValue.trim() || sending ? 'var(--lumen-text-muted)' : '#fff',
              opacity: !inputValue.trim() || sending ? 0.4 : 1,
            }}
            aria-label="Send message"
          >
            <svg
              width="14"
              height="14"
              viewBox="0 0 14 14"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.8"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
            >
              <path d="M12 7L2 2l2.5 5L2 12l10-5z" />
            </svg>
          </button>
        </div>
        <p className="mt-1.5 text-center text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
          ↵ send &nbsp;·&nbsp; ⇧↵ new line
        </p>
      </div>
    </div>
  );
}
