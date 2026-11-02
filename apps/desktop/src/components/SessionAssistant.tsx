import { marked } from 'marked';
import { type ReactNode, memo, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useMargins } from '../hooks/useMargins.js';
import { type ChatMessage, useSessionChat } from '../hooks/useSessionChat.js';
import { APP_NAME } from '../lib/brand.js';
import { parseTimestampCitations } from '../lib/summaryTimestampCitations.js';

marked.use({ breaks: true });

export const ASSISTANT_STARTERS = [
  {
    title: 'Catch me up',
    description: 'A concise brief of the outcome and what matters now.',
    prompt:
      'Catch me up on this meeting. Lead with the outcome, then decisions, actions, and open questions. Cite every factual point.',
  },
  {
    title: 'What changed?',
    description: 'Find reversals, scope changes, new dates, and superseded plans.',
    prompt:
      'What changed during this meeting? Preserve the final state and cite both the earlier and later evidence for reversals.',
  },
  {
    title: 'Unresolved decisions',
    description: 'Surface open choices, disagreement, risks, and missing owners.',
    prompt:
      'List unresolved decisions and blockers. Do not turn suggestions into decisions. Cite each item.',
  },
  {
    title: 'Draft follow-up',
    description: 'Create a professional email using only confirmed meeting facts.',
    prompt:
      'Draft a concise follow-up email from this meeting. Include only confirmed decisions and commitments, preserve conditions, and cite the source after each factual paragraph.',
  },
] as const;

const ASSISTANT_EVIDENCE_FALLBACK_PREFIXES = [
  "I couldn't verify that answer against this meeting's transcript",
  'Not found in this meeting. The generated answer did not include transcript evidence',
] as const;

function isAssistantAbstention(content: string): boolean {
  return (
    !isAssistantEvidenceFallback(content) &&
    content.trim().toLowerCase().startsWith('not found in this meeting.')
  );
}

function isAssistantEvidenceFallback(content: string): boolean {
  const value = content.trim();
  return ASSISTANT_EVIDENCE_FALLBACK_PREFIXES.some((prefix) => value.startsWith(prefix));
}

interface Props {
  connectionControls?: ReactNode;
  meetingId: string;
  isLive: boolean;
  captureDurationMs?: number | null;
  onClose: () => void;
  onJumpToTranscript?: ((startMs: number) => void) | undefined;
}

function formatCaptureEnd(durationMs: number | null | undefined): string | null {
  if (durationMs == null || !Number.isFinite(durationMs) || durationMs <= 0) return null;
  const totalSeconds = Math.floor(durationMs / 1000);
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;
  return hours > 0
    ? `${hours}:${String(minutes).padStart(2, '0')}:${String(seconds).padStart(2, '0')}`
    : `${String(minutes).padStart(2, '0')}:${String(seconds).padStart(2, '0')}`;
}

function escapeSourceHtml(value: string): string {
  return value.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
}

function citationLinks(value: string): string {
  const citations = parseTimestampCitations(value);
  if (citations.length === 0) return value;
  let result = value;
  for (let index = citations.length - 1; index >= 0; index -= 1) {
    const citation = citations[index];
    if (!citation) continue;
    const startMs = citation.ranges[0]?.startMs;
    if (startMs === undefined) continue;
    const label = citation.rawText.slice(1, -1);
    const replacement = `[${label}](#lumen-evidence-${startMs} "Open transcript evidence")`;
    result = `${result.slice(0, citation.index)}${replacement}${result.slice(citation.index + citation.length)}`;
  }
  return result;
}

const ASSISTANT_MARKDOWN_TAGS = new Set([
  'A',
  'BLOCKQUOTE',
  'BR',
  'CODE',
  'DEL',
  'EM',
  'H1',
  'H2',
  'H3',
  'H4',
  'H5',
  'H6',
  'HR',
  'LI',
  'OL',
  'P',
  'PRE',
  'STRONG',
  'TABLE',
  'TBODY',
  'TD',
  'TH',
  'THEAD',
  'TR',
  'UL',
]);

/** Sanitizes marked output and permits only Lumen's local evidence links. */
export function sanitizeAssistantHtml(html: string): string {
  if (typeof DOMParser === 'undefined') return escapeSourceHtml(html);
  const document = new DOMParser().parseFromString(`<body>${html}</body>`, 'text/html');
  for (const element of Array.from(document.body.querySelectorAll('*'))) {
    if (element.tagName === 'IMG') {
      element.remove();
      continue;
    }
    if (!ASSISTANT_MARKDOWN_TAGS.has(element.tagName)) {
      element.replaceWith(...Array.from(element.childNodes));
      continue;
    }
    const evidenceHref =
      element.tagName === 'A' &&
      // Per-session evidence links AND cross-meeting citation links (LUM-0059)
      // are the only hrefs allowed to survive sanitization.
      element.getAttribute('href')?.match(/^#lumen-(evidence-\d+|xm-\d+-\d+)$/)?.[0];
    for (const attribute of Array.from(element.attributes)) {
      element.removeAttribute(attribute.name);
    }
    if (evidenceHref) {
      element.setAttribute('href', evidenceHref);
      element.setAttribute('title', 'Open transcript evidence');
    } else if (element.tagName === 'A') {
      element.replaceWith(...Array.from(element.childNodes));
    }
  }
  return document.body.innerHTML;
}

const MarkdownContent = memo(function MarkdownContent({
  content,
  onJumpToTranscript,
}: {
  content: string;
  onJumpToTranscript?: ((startMs: number) => void) | undefined;
}) {
  const html = useMemo(() => {
    try {
      const safeMarkdown = citationLinks(escapeSourceHtml(content));
      const result = marked.parse(safeMarkdown);
      return typeof result === 'string' ? sanitizeAssistantHtml(result) : escapeSourceHtml(content);
    } catch {
      return escapeSourceHtml(content);
    }
  }, [content]);

  return (
    <div
      className="lumen-md"
      onClick={(event) => {
        const target = (event.target as HTMLElement).closest<HTMLAnchorElement>('a');
        const match = target?.getAttribute('href')?.match(/^#lumen-evidence-(\d+)$/);
        if (!match?.[1]) return;
        event.preventDefault();
        onJumpToTranscript?.(Number(match[1]));
      }}
      onKeyDown={(event) => {
        if (event.key !== 'Enter') return;
        const target = (event.target as HTMLElement).closest<HTMLAnchorElement>('a');
        const match = target?.getAttribute('href')?.match(/^#lumen-evidence-(\d+)$/);
        if (!match?.[1]) return;
        event.preventDefault();
        onJumpToTranscript?.(Number(match[1]));
      }}
      // biome-ignore lint/security/noDangerouslySetInnerHtml: source HTML is escaped before Markdown rendering
      dangerouslySetInnerHTML={{ __html: html }}
    />
  );
});

function TypingState() {
  return (
    <div className="flex items-center gap-3 py-3" aria-live="polite">
      <span className="inline-flex items-center gap-1" aria-hidden="true">
        {[0, 1, 2].map((index) => (
          <span
            key={index}
            className="lumen-spinner-dot"
            style={{ animationDelay: `${index * 150}ms` }}
          />
        ))}
      </span>
      <span className="text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
        Finding evidence in this meeting…
      </span>
    </div>
  );
}

const Message = memo(function Message({
  message,
  onJumpToTranscript,
  onRetry,
  onRefine,
  onSave,
}: {
  message: ChatMessage;
  onJumpToTranscript?: ((startMs: number) => void) | undefined;
  onRetry?: (() => void) | undefined;
  onRefine?: (() => void) | undefined;
  onSave?: ((content: string) => Promise<boolean>) | undefined;
}) {
  const [actionStatus, setActionStatus] = useState<'idle' | 'copied' | 'saved' | 'error'>('idle');
  const [feedback, setFeedback] = useState<string | null>(null);
  if (message.pending) return <TypingState />;
  const isUser = message.role === 'user';
  const evidenceCount = parseTimestampCitations(message.content).length;
  const hasEvidence = evidenceCount > 0;
  const isAbstention =
    !isUser &&
    (message.outcome === 'not_in_capture' ||
      (message.outcome == null && isAssistantAbstention(message.content)));
  const isEvidenceFallback =
    !isUser &&
    (message.outcome === 'verification_failed' ||
      (message.outcome == null && isAssistantEvidenceFallback(message.content)));

  if (message.error && !message.content) {
    return (
      <div
        className="rounded-2xl p-4"
        style={{
          background: 'var(--lumen-status-warn-bg)',
          border: '1px solid var(--lumen-status-warn-border)',
          color: 'var(--lumen-status-warn-text)',
        }}
      >
        <p className="text-sm font-medium">The Assistant could not finish that answer.</p>
        <p className="mt-1 text-sm">{message.error}</p>
        {onRetry ? (
          <button
            type="button"
            className="lumen-interactive-hover mt-3 min-h-11 rounded-xl px-4 text-sm font-medium"
            style={{ border: '1px solid var(--lumen-status-warn-border)' }}
            onClick={onRetry}
          >
            Retry the same question
          </button>
        ) : null}
      </div>
    );
  }

  return (
    <article
      className={isUser ? 'ml-auto max-w-[78%]' : 'max-w-3xl'}
      aria-label={isUser ? 'Your question' : `${APP_NAME} answer`}
    >
      <div
        className={isUser ? 'rounded-2xl rounded-br-md px-4 py-3 text-sm' : 'text-sm leading-7'}
        style={
          isUser
            ? {
                background: 'color-mix(in srgb, var(--lumen-accent-from) 16%, transparent)',
                border: '1px solid color-mix(in srgb, var(--lumen-accent-from) 38%, transparent)',
                color: 'var(--lumen-text-primary)',
              }
            : { color: 'var(--lumen-text-primary)' }
        }
      >
        {isUser ? (
          <span className="whitespace-pre-wrap">{message.content}</span>
        ) : isEvidenceFallback ? (
          <output
            className="rounded-2xl p-4"
            style={{
              background: 'var(--lumen-status-warn-bg)',
              border: '1px solid var(--lumen-status-warn-border)',
              color: 'var(--lumen-status-warn-text)',
            }}
          >
            <p className="font-semibold">I couldn&apos;t verify an answer</p>
            <p className="mt-1 leading-6">
              The response did not include usable transcript timestamps, so Lumen withheld it. This
              is a verification failure—not proof that the topic was absent.
            </p>
          </output>
        ) : (
          <MarkdownContent content={message.content} onJumpToTranscript={onJumpToTranscript} />
        )}
      </div>
      {!isUser && message.content ? (
        <div className="mt-3">
          <div className="flex flex-wrap items-center gap-2">
            <span
              className="rounded-full px-2.5 py-1 text-xs"
              style={{
                background:
                  hasEvidence || isAbstention
                    ? 'var(--lumen-status-info-bg)'
                    : 'var(--lumen-status-warn-bg)',
                border: `1px solid ${hasEvidence || isAbstention ? 'var(--lumen-status-info-border)' : 'var(--lumen-status-warn-border)'}`,
                color:
                  hasEvidence || isAbstention
                    ? 'var(--lumen-status-info-text)'
                    : 'var(--lumen-status-warn-text)',
              }}
            >
              {hasEvidence
                ? `${evidenceCount} transcript ${evidenceCount === 1 ? 'source' : 'sources'}`
                : isEvidenceFallback
                  ? 'Answer withheld for verification'
                  : isAbstention
                    ? 'No supported answer found'
                    : 'Evidence missing — verify this answer'}
            </span>
            <span className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
              {hasEvidence
                ? 'Select a timestamp to inspect the source.'
                : isEvidenceFallback
                  ? 'Retry once, or edit the question to ask for one specific decision, owner, or topic.'
                  : isAbstention
                    ? 'No transcript evidence supports a factual answer to this question.'
                    : 'No transcript timestamp was returned; treat factual claims as unverified.'}
            </span>
          </div>
          <div className="mt-2 flex flex-wrap items-center gap-2">
            {isEvidenceFallback && onRetry ? (
              <button
                type="button"
                className="lumen-interactive-hover min-h-11 rounded-xl px-3 text-xs font-medium"
                style={{ color: 'var(--lumen-status-info-text)' }}
                onClick={onRetry}
              >
                Retry with evidence
              </button>
            ) : null}
            {(isEvidenceFallback || isAbstention) && onRefine ? (
              <button
                type="button"
                className="lumen-interactive-hover min-h-11 rounded-xl px-3 text-xs font-medium"
                style={{ color: 'var(--lumen-text-secondary)' }}
                onClick={onRefine}
              >
                Edit question
              </button>
            ) : null}
            {isEvidenceFallback ? null : (
              <button
                type="button"
                className="lumen-interactive-hover min-h-11 rounded-xl px-3 text-xs font-medium"
                style={{ color: 'var(--lumen-text-secondary)' }}
                onClick={async () => {
                  try {
                    await navigator.clipboard.writeText(message.content);
                    setActionStatus('copied');
                  } catch {
                    setActionStatus('error');
                  }
                }}
              >
                Copy answer
              </button>
            )}
            {onSave && !isEvidenceFallback ? (
              <button
                type="button"
                className="lumen-interactive-hover min-h-11 rounded-xl px-3 text-xs font-medium"
                style={{ color: 'var(--lumen-text-secondary)' }}
                onClick={async () => {
                  setActionStatus((await onSave(message.content)) ? 'saved' : 'error');
                }}
              >
                Save to notes
              </button>
            ) : null}
            {actionStatus !== 'idle' ? (
              <output
                className="text-xs"
                style={{
                  color:
                    actionStatus === 'error'
                      ? 'var(--lumen-status-warn-text)'
                      : 'var(--lumen-text-muted)',
                }}
              >
                {actionStatus === 'copied'
                  ? 'Copied'
                  : actionStatus === 'saved'
                    ? 'Saved as a private note'
                    : 'Could not complete that action'}
              </output>
            ) : null}
          </div>
          {isEvidenceFallback ? null : (
            <div className="mt-2 space-y-2">
              <div className="flex flex-wrap items-center gap-2">
                <span className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                  Was this answer useful?
                </span>
                {(
                  [
                    ['helpful', 'Helpful'],
                    ['needs-work', 'Needs work'],
                  ] as const
                ).map(([value, label]) => (
                  <button
                    key={value}
                    type="button"
                    aria-pressed={
                      feedback === value ||
                      (value === 'needs-work' && feedback != null && feedback !== 'helpful')
                    }
                    className="lumen-interactive-hover min-h-11 rounded-xl px-3 text-xs"
                    style={{
                      color:
                        feedback === value ||
                        (value === 'needs-work' && feedback != null && feedback !== 'helpful')
                          ? 'var(--lumen-status-info-text)'
                          : 'var(--lumen-text-secondary)',
                      border: '1px solid var(--lumen-glass-border)',
                      background:
                        feedback === value ||
                        (value === 'needs-work' && feedback != null && feedback !== 'helpful')
                          ? 'var(--lumen-status-info-bg)'
                          : 'transparent',
                    }}
                    onClick={() => {
                      setFeedback(value);
                      if (value === 'helpful') {
                        try {
                          localStorage.setItem(`lumen:assistant-feedback:${message.id}`, value);
                        } catch {
                          // Feedback remains visible for this open panel if storage is unavailable.
                        }
                      }
                    }}
                  >
                    {label}
                  </button>
                ))}
                {feedback === 'helpful' ? (
                  <output className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                    Saved on this device
                  </output>
                ) : null}
              </div>
              {feedback && feedback !== 'helpful' ? (
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                    What needs work?
                  </span>
                  {(
                    [
                      ['unsupported', 'Unsupported'],
                      ['incomplete', 'Incomplete'],
                      ['wrong-attribution', 'Wrong attribution'],
                      ['wrong-scope', 'Wrong scope'],
                      ['unhelpful', 'Unhelpful'],
                    ] as const
                  ).map(([value, label]) => (
                    <button
                      key={value}
                      type="button"
                      aria-pressed={feedback === value}
                      className="lumen-interactive-hover min-h-11 rounded-xl px-3 text-xs"
                      style={{
                        color:
                          feedback === value
                            ? 'var(--lumen-status-info-text)'
                            : 'var(--lumen-text-secondary)',
                        border: '1px solid var(--lumen-glass-border)',
                        background:
                          feedback === value ? 'var(--lumen-status-info-bg)' : 'transparent',
                      }}
                      onClick={() => {
                        setFeedback(value);
                        try {
                          localStorage.setItem(`lumen:assistant-feedback:${message.id}`, value);
                        } catch {
                          // Feedback remains visible for this open panel if storage is unavailable.
                        }
                      }}
                    >
                      {label}
                    </button>
                  ))}
                  {feedback !== 'needs-work' ? (
                    <output className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                      Saved on this device
                    </output>
                  ) : null}
                </div>
              ) : null}
            </div>
          )}
        </div>
      ) : null}
    </article>
  );
});

export function SessionAssistant({
  meetingId,
  isLive,
  captureDurationMs,
  onClose,
  onJumpToTranscript,
  connectionControls,
}: Props) {
  const { messages, sending, historyLoading, historyError, send, clearHistory, stop, reload } =
    useSessionChat(meetingId);
  const { addNote } = useMargins(meetingId);
  const [inputValue, setInputValue] = useState('');
  const [showClearConfirm, setShowClearConfirm] = useState(false);
  const messagesEndRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const captureEnd = formatCaptureEnd(captureDurationMs);

  useEffect(() => {
    if (messages.length > 0) {
      messagesEndRef.current?.scrollIntoView({ behavior: 'smooth' });
    }
  }, [messages]);

  const submit = useCallback(
    async (text = inputValue) => {
      const value = text.trim();
      if (!value || sending) return;
      setInputValue('');
      if (inputRef.current) inputRef.current.style.height = 'auto';
      await send(value);
    },
    [inputValue, send, sending]
  );

  const retryText = useMemo(() => {
    let lastRetryIndex = -1;
    for (let index = messages.length - 1; index >= 0; index -= 1) {
      const message = messages[index];
      if (
        message?.error ||
        (message?.role === 'assistant' &&
          (message.outcome === 'verification_failed' ||
            isAssistantEvidenceFallback(message.content)))
      ) {
        lastRetryIndex = index;
        break;
      }
    }
    if (lastRetryIndex < 0) return '';
    for (let index = lastRetryIndex - 1; index >= 0; index -= 1) {
      const message = messages[index];
      if (message?.role === 'user') return message.content;
    }
    return '';
  }, [messages]);

  const empty = messages.length === 0;
  const orphanedQuestion =
    !sending && messages.at(-1)?.role === 'user' ? (messages.at(-1)?.content ?? '') : '';

  return (
    <section
      // `@container` rather than a viewport breakpoint: this now lives in a
      // 380px rail on a wide screen, where `sm:`/`lg:` still fire off the
      // window and would lay a narrow column out as if it were the page.
      className="@container mx-auto flex h-full w-full max-w-6xl flex-col overflow-hidden"
      aria-label="AI Assistant"
    >
      <header
        className="flex items-center justify-between gap-3 border-b px-4 py-3 sm:px-6"
        style={{ borderColor: 'var(--lumen-glass-border)' }}
      >
        <div className="min-w-0">
          <div className="flex items-center gap-2">
            <h2 className="text-base font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
              AI Assistant
            </h2>
            {isLive ? (
              <span className="lumen-pill-live rounded-full px-2 py-0.5 text-[10px]">Live</span>
            ) : null}
            <span
              className="rounded-full px-2 py-0.5 text-[10px] font-medium"
              style={{
                background: 'var(--lumen-status-success-bg)',
                border: '1px solid var(--lumen-status-success-border)',
                color: 'var(--lumen-status-success-text)',
              }}
            >
              Private
            </span>
          </div>
          <p
            className="mt-0.5 hidden text-xs sm:block"
            style={{ color: 'var(--lumen-text-muted)' }}
          >
            This meeting ·{' '}
            {isLive
              ? captureEnd
                ? `captured 00:00–${captureEnd} · provisional`
                : 'captured so far · provisional'
              : captureEnd
                ? `completed transcript · captured 00:00–${captureEnd}`
                : 'completed transcript'}{' '}
            · general knowledge off
          </p>
        </div>
        <div className="flex items-center gap-2">
          {sending ? (
            <button
              type="button"
              className="lumen-danger-hover min-h-11 rounded-xl px-3 text-sm font-medium"
              style={{ color: 'var(--lumen-status-warn-text)' }}
              onClick={() => void stop()}
            >
              Stop answer
            </button>
          ) : null}
          {messages.length > 0 ? (
            <button
              type="button"
              className="lumen-interactive-hover min-h-11 rounded-xl px-3 text-sm"
              style={{ color: 'var(--lumen-text-secondary)' }}
              onClick={() => setShowClearConfirm(true)}
            >
              Clear thread
            </button>
          ) : null}
          <button
            type="button"
            className="lumen-interactive-hover flex h-11 w-11 items-center justify-center rounded-xl"
            style={{ color: 'var(--lumen-text-secondary)' }}
            onClick={onClose}
            aria-label="Close AI Assistant"
            title="Close AI Assistant"
          >
            <svg
              width="18"
              height="18"
              viewBox="0 0 18 18"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.8"
              strokeLinecap="round"
              aria-hidden="true"
            >
              <path d="M3 3l12 12M15 3L3 15" />
            </svg>
          </button>
        </div>
      </header>

      {showClearConfirm ? (
        <div
          className="mx-4 mt-3 flex flex-wrap items-center justify-between gap-3 rounded-2xl px-4 py-3 text-sm sm:mx-6"
          style={{
            background: 'var(--lumen-status-warn-bg)',
            border: '1px solid var(--lumen-status-warn-border)',
            color: 'var(--lumen-status-warn-text)',
          }}
        >
          <span>Clear this private thread? The meeting and recap stay unchanged.</span>
          <div className="flex gap-2">
            <button
              type="button"
              className="lumen-interactive-hover min-h-11 rounded-xl px-3"
              onClick={() => setShowClearConfirm(false)}
            >
              Cancel
            </button>
            <button
              type="button"
              className="lumen-danger-hover min-h-11 rounded-xl px-3 font-medium"
              onClick={() => {
                void clearHistory();
                setShowClearConfirm(false);
              }}
            >
              Clear thread
            </button>
          </div>
        </div>
      ) : null}

      <div className="min-h-0 flex-1 overflow-y-auto px-4 py-6 @md:px-6 @2xl:px-10">
        {historyLoading ? (
          <output
            className="mx-auto max-w-4xl rounded-2xl p-5 text-sm"
            style={{
              background: 'var(--lumen-glass-fill)',
              border: '1px solid var(--lumen-glass-border)',
              color: 'var(--lumen-text-secondary)',
            }}
          >
            Loading this private thread…
          </output>
        ) : historyError ? (
          <div
            className="mx-auto max-w-4xl rounded-2xl p-5"
            role="alert"
            style={{
              background: 'var(--lumen-status-warn-bg)',
              border: '1px solid var(--lumen-status-warn-border)',
              color: 'var(--lumen-status-warn-text)',
            }}
          >
            <p className="text-sm font-semibold">Couldn&apos;t load this private thread</p>
            <p className="mt-1 text-sm leading-6">{historyError}</p>
            <button
              type="button"
              className="lumen-interactive-hover mt-3 min-h-11 rounded-xl px-4 text-sm font-medium"
              style={{ border: '1px solid var(--lumen-status-warn-border)' }}
              onClick={() => void reload()}
            >
              Retry loading thread
            </button>
          </div>
        ) : empty ? (
          <div className="mx-auto max-w-4xl">
            {connectionControls}
            <div className="max-w-2xl">
              <p
                className="text-xs font-semibold uppercase tracking-[0.12em]"
                style={{ color: 'var(--lumen-accent-from)' }}
              >
                Meeting-grounded workspace
              </p>
              <h3
                className="mt-2 text-xl font-semibold leading-tight sm:text-2xl"
                style={{ color: 'var(--lumen-text-primary)' }}
              >
                Investigate the conversation, not the model&apos;s memory.
              </h3>
              <p
                className="mt-3 text-sm leading-6"
                style={{ color: 'var(--lumen-text-secondary)' }}
              >
                Ask about decisions, changes, commitments, or draft follow-up. Factual answers
                should include transcript evidence; when the source is silent, {APP_NAME} will say
                so.
              </p>
            </div>

            <div
              className="mt-5 flex items-start gap-3 rounded-2xl p-4 text-sm"
              style={{
                background: 'var(--lumen-status-info-bg)',
                border: '1px solid var(--lumen-status-info-border)',
                color: 'var(--lumen-status-info-text)',
              }}
            >
              <svg
                className="mt-0.5 shrink-0"
                width="16"
                height="16"
                viewBox="0 0 16 16"
                fill="none"
                stroke="currentColor"
                strokeWidth="1.5"
                aria-hidden="true"
              >
                <circle cx="8" cy="8" r="6.5" />
                <path d="M8 7v4M8 4.5h.01" />
              </svg>
              <span>
                {isLive
                  ? 'Coverage begins when capture started. Live answers are provisional and cannot recover discussion from before capture.'
                  : 'Scope is limited to this meeting. Previous meetings, email, files, and the web are not searched.'}
              </span>
            </div>

            <div className="mt-8 grid gap-3 @lg:grid-cols-2">
              {ASSISTANT_STARTERS.map((starter) => (
                <button
                  key={starter.title}
                  type="button"
                  className="lumen-interactive-hover min-h-24 rounded-2xl p-4 text-left transition-colors"
                  style={{
                    background: 'var(--lumen-glass-fill)',
                    border: '1px solid var(--lumen-glass-border)',
                  }}
                  onClick={() => void submit(starter.prompt)}
                  disabled={sending}
                >
                  <span
                    className="block text-sm font-semibold"
                    style={{ color: 'var(--lumen-text-primary)' }}
                  >
                    {starter.title}
                  </span>
                  <span
                    className="mt-1.5 block text-xs leading-5"
                    style={{ color: 'var(--lumen-text-secondary)' }}
                  >
                    {starter.description}
                  </span>
                </button>
              ))}
            </div>
          </div>
        ) : (
          <div className="mx-auto flex max-w-4xl flex-col gap-7">
            {messages.map((message, messageIndex) => {
              let priorQuestion = '';
              for (let index = messageIndex - 1; index >= 0; index -= 1) {
                if (messages[index]?.role === 'user') {
                  priorQuestion = messages[index]?.content ?? '';
                  break;
                }
              }
              const needsRecovery =
                message.error ||
                (message.role === 'assistant' &&
                  (message.outcome === 'verification_failed' ||
                    isAssistantEvidenceFallback(message.content)));
              const canRefine =
                message.role === 'assistant' &&
                (message.outcome === 'verification_failed' ||
                  message.outcome === 'not_in_capture' ||
                  isAssistantEvidenceFallback(message.content) ||
                  isAssistantAbstention(message.content));
              return (
                <Message
                  key={message.id}
                  message={message}
                  onJumpToTranscript={onJumpToTranscript}
                  onRetry={
                    needsRecovery && retryText
                      ? () => {
                          void submit(retryText);
                        }
                      : undefined
                  }
                  onRefine={
                    canRefine && priorQuestion
                      ? () => {
                          setInputValue(priorQuestion);
                          queueMicrotask(() => inputRef.current?.focus());
                        }
                      : undefined
                  }
                  onSave={async (content) => {
                    const note = await addNote(`Assistant answer\n\n${content}`, 0);
                    return note !== null;
                  }}
                />
              );
            })}
            {orphanedQuestion ? (
              <div
                className="max-w-3xl rounded-2xl p-4"
                role="alert"
                style={{
                  background: 'var(--lumen-status-warn-bg)',
                  border: '1px solid var(--lumen-status-warn-border)',
                  color: 'var(--lumen-status-warn-text)',
                }}
              >
                <p className="text-sm font-semibold">The previous answer was interrupted</p>
                <p className="mt-1 text-sm leading-6">
                  Your question is saved, but no answer was completed. You can retry it without
                  retyping.
                </p>
                <button
                  type="button"
                  className="lumen-interactive-hover mt-3 min-h-11 rounded-xl px-4 text-sm font-medium"
                  style={{ border: '1px solid var(--lumen-status-warn-border)' }}
                  onClick={() => void submit(orphanedQuestion)}
                >
                  Retry interrupted question
                </button>
              </div>
            ) : null}
          </div>
        )}
        <div ref={messagesEndRef} />
      </div>

      <footer
        className="border-t px-4 py-3 sm:px-6"
        style={{ borderColor: 'var(--lumen-glass-border)' }}
      >
        <div className="mx-auto max-w-4xl">
          {connectionControls}
          <div
            className="flex items-end gap-2 rounded-2xl p-2 pl-4"
            style={{
              background: 'var(--lumen-input-fill)',
              border: '1px solid var(--lumen-input-border)',
            }}
          >
            <textarea
              ref={inputRef}
              rows={1}
              className="min-h-11 max-h-36 flex-1 resize-none bg-transparent py-2.5 text-sm outline-none"
              style={{ color: 'var(--lumen-text-primary)' }}
              placeholder={sending ? 'Finding evidence…' : 'Ask about this meeting…'}
              value={inputValue}
              disabled={sending}
              onChange={(event) => {
                setInputValue(event.target.value);
                event.target.style.height = 'auto';
                event.target.style.height = `${event.target.scrollHeight}px`;
              }}
              onKeyDown={(event) => {
                if (event.key === 'Enter' && !event.shiftKey) {
                  event.preventDefault();
                  void submit();
                }
              }}
            />
            <button
              type="button"
              className="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl transition-opacity"
              style={{
                background:
                  inputValue.trim() && !sending
                    ? 'color-mix(in srgb, var(--lumen-accent-from) 18%, transparent)'
                    : 'var(--lumen-hover-surface)',
                border: '1px solid var(--lumen-input-border)',
                color:
                  inputValue.trim() && !sending
                    ? 'var(--lumen-accent-from)'
                    : 'var(--lumen-text-muted)',
                opacity: inputValue.trim() && !sending ? 1 : 0.55,
              }}
              disabled={!inputValue.trim() || sending}
              onClick={() => void submit()}
              aria-label="Send question"
            >
              <svg
                width="18"
                height="18"
                viewBox="0 0 18 18"
                fill="none"
                stroke="currentColor"
                strokeWidth="1.8"
                strokeLinecap="round"
                strokeLinejoin="round"
                aria-hidden="true"
              >
                <path d="M15 9L3 3l2.7 6L3 15l12-6z" />
              </svg>
            </button>
          </div>
          <p className="mt-2 text-center text-[11px]" style={{ color: 'var(--lumen-text-muted)' }}>
            Enter to send · Shift + Enter for a new line · verify important decisions in the source
          </p>
        </div>
      </footer>
    </section>
  );
}
