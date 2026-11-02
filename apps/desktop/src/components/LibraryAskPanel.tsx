import { invoke } from '@tauri-apps/api/core';
import { marked } from 'marked';
import { useCallback, useMemo, useRef, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { assistantErrorMessage } from '../hooks/useSessionChat.js';
import {
  type CrossMeetingAnswer,
  linkifyCrossMeetingCitations,
  resolveCrossMeetingHref,
} from '../lib/crossMeetingCitations.js';
import { sanitizeAssistantHtml } from './SessionAssistant.js';

/** Mirrors the Rust abstention/withheld sentinels (cross_meeting_chat.rs). */
const ABSTENTION_PREFIX = 'not found in your meetings.';
const UNVERIFIED_PREFIX = "I couldn't verify that answer against your meeting snippets";

function escapeSourceHtml(value: string): string {
  return value.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
}

/**
 * Ask-across-meetings panel (LUM-0059 Stage A): single-turn question over the
 * whole library. Answers cite `[S<n> MM:SS]`; clicking a citation opens that
 * snippet's meeting at the cited moment.
 */
export function LibraryAskPanel({ onClose }: { onClose: () => void }) {
  const navigate = useNavigate();
  const [query, setQuery] = useState('');
  const [asking, setAsking] = useState(false);
  const [answer, setAnswer] = useState<CrossMeetingAnswer | null>(null);
  const [error, setError] = useState<string | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  const ask = useCallback(async () => {
    const value = query.trim();
    if (!value || asking) return;
    setAsking(true);
    setError(null);
    setAnswer(null);
    try {
      const result = await invoke<CrossMeetingAnswer>('ask_across_meetings', { query: value });
      // Defensive: an unexpected IPC payload (wrong runtime, drifted contract)
      // must degrade to the error state, never crash the page at render.
      if (
        result === null ||
        typeof result !== 'object' ||
        typeof result.reply !== 'string' ||
        !Array.isArray(result.snippets)
      ) {
        throw new Error('Ask is unavailable in this environment.');
      }
      setAnswer(result);
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      setError(message.startsWith('PERSONAL_AI: ') ? assistantErrorMessage(message) : message);
    } finally {
      setAsking(false);
    }
  }, [asking, query]);

  const isAbstention = answer?.reply.trim().toLowerCase().startsWith(ABSTENTION_PREFIX) ?? false;
  const isUnverified = answer?.reply.trim().startsWith(UNVERIFIED_PREFIX) ?? false;
  const grounded = answer !== null && !isAbstention && !isUnverified;

  const html = useMemo(() => {
    if (!answer) return '';
    try {
      const linked = linkifyCrossMeetingCitations(escapeSourceHtml(answer.reply), answer.snippets);
      const parsed = marked.parse(linked);
      return typeof parsed === 'string' ? sanitizeAssistantHtml(parsed) : '';
    } catch {
      return escapeSourceHtml(answer.reply);
    }
  }, [answer]);

  const openCitation = useCallback(
    (href: string) => {
      if (!answer) return;
      const target = resolveCrossMeetingHref(href, answer.snippets);
      if (!target) return;
      // `/echo` is the transcript tab — the only route that consumes the `?t=`
      // anchor (same navigation the per-session assistant's citations use).
      navigate(`/sessions/${target.meetingId}/echo?t=${target.startMs}`);
    },
    [answer, navigate]
  );

  return (
    <section
      className="mb-4 rounded-2xl border px-4 py-4"
      style={{ borderColor: 'var(--lumen-glass-border)', background: 'var(--lumen-glass-fill)' }}
      aria-label="Ask across meetings"
    >
      <div className="flex items-start justify-between gap-3">
        <div>
          <h2 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
            Ask your meetings
          </h2>
          <p className="mt-0.5 text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
            Answers come only from your own meetings, with citations you can open.
          </p>
        </div>
        <button
          type="button"
          className="lumen-interactive-hover rounded-lg px-2 py-1 text-xs"
          style={{ color: 'var(--lumen-text-muted)' }}
          onClick={onClose}
        >
          Close
        </button>
      </div>

      <div
        className="mt-3 flex items-center gap-2 rounded-xl p-1.5 pl-3"
        style={{
          background: 'var(--lumen-input-fill)',
          border: '1px solid var(--lumen-input-border)',
        }}
      >
        <input
          ref={inputRef}
          className="min-h-9 flex-1 bg-transparent text-sm outline-none"
          style={{ color: 'var(--lumen-text-primary)' }}
          placeholder={
            asking ? 'Searching your meetings…' : 'e.g. What did we decide about the launch?'
          }
          value={query}
          disabled={asking}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === 'Enter') void ask();
          }}
        />
        <button
          type="button"
          className="lumen-interactive-hover min-h-9 rounded-lg px-3 text-sm font-medium disabled:opacity-50"
          style={{ color: 'var(--lumen-accent-from)' }}
          disabled={!query.trim() || asking}
          onClick={() => void ask()}
        >
          {asking ? 'Asking…' : 'Ask'}
        </button>
      </div>

      {error ? (
        <div
          className="mt-3 rounded-xl border px-3 py-2 text-sm"
          role="alert"
          style={{
            borderColor: 'var(--lumen-status-warn-border)',
            background: 'var(--lumen-status-warn-bg)',
            color: 'var(--lumen-status-warn-text)',
          }}
        >
          {error}
        </div>
      ) : null}

      {answer ? (
        <div className="mt-3">
          <span
            className="rounded-full px-2.5 py-1 text-xs"
            style={{
              background: grounded ? 'var(--lumen-status-info-bg)' : 'var(--lumen-status-warn-bg)',
              border: `1px solid ${grounded ? 'var(--lumen-status-info-border)' : 'var(--lumen-status-warn-border)'}`,
              color: grounded ? 'var(--lumen-status-info-text)' : 'var(--lumen-status-warn-text)',
            }}
          >
            {grounded
              ? `Grounded in ${answer.snippets.length} snippet${answer.snippets.length === 1 ? '' : 's'} from your meetings`
              : isAbstention
                ? 'No supported answer found'
                : 'Answer withheld — could not verify'}
          </span>
          <div
            className="lumen-md mt-2 text-sm leading-7"
            style={{ color: 'var(--lumen-text-primary)' }}
            onClick={(event) => {
              const link = (event.target as HTMLElement).closest<HTMLAnchorElement>('a');
              const href = link?.getAttribute('href');
              if (!href?.startsWith('#lumen-xm-')) return;
              event.preventDefault();
              openCitation(href);
            }}
            onKeyDown={(event) => {
              if (event.key !== 'Enter') return;
              const link = (event.target as HTMLElement).closest<HTMLAnchorElement>('a');
              const href = link?.getAttribute('href');
              if (!href?.startsWith('#lumen-xm-')) return;
              event.preventDefault();
              openCitation(href);
            }}
            // biome-ignore lint/security/noDangerouslySetInnerHtml: source is escaped, then sanitized by sanitizeAssistantHtml
            dangerouslySetInnerHTML={{ __html: html }}
          />
        </div>
      ) : null}
    </section>
  );
}
