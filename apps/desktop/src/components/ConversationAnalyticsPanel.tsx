import type { ConversationAnalytics } from '@lumen/core';
import { useEffect, useId, useRef, useState } from 'react';
import { speakerCaptionName } from '../lib/speakerDisplay.js';

/** Shared safe-name boundary used by the post-meeting insights consumer. */
export function conversationInsightSpeakerName(
  speakerId: string,
  speakerMap: Map<string, string>,
  speakerOrder: string[]
): string {
  return speakerCaptionName(speakerId, speakerMap, speakerOrder);
}

interface ConversationAnalyticsPanelProps {
  analytics: ConversationAnalytics;
  /** Resolve a speaker's display name (falls back to "Speaker N" upstream). */
  nameFor: (speakerId: string) => string;
  /** Optional per-speaker bar colour, matching the transcript speaker rails. */
  colorFor?: (speakerId: string) => string;
}

function formatDurationMs(ms: number): string {
  const totalSec = Math.round(ms / 1000);
  const m = Math.floor(totalSec / 60);
  const s = totalSec % 60;
  return m > 0 ? `${m}m ${s}s` : `${s}s`;
}

/**
 * Conversation insights (LUM-0052): per-speaker talk-time share as a bar chart,
 * plus longest monologue and question counts. Presentational — the caller feeds
 * the computed `analytics` (from `deriveConversationAnalytics`) and a name/colour
 * resolver. Renders nothing when no one has spoken. These numbers are honest
 * because Lumen's speakers are acoustically corrected.
 */
export function ConversationAnalyticsPanel({
  analytics,
  nameFor,
  colorFor,
}: ConversationAnalyticsPanelProps) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const panelId = useId();

  // A click anywhere else, or Escape wherever focus is, closes the panel, like the other
  // popovers in the app. Listening on the document matters in the macOS web view: a mouse
  // click there does not focus the button, so a key handler on the panel would never hear it.
  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: PointerEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) setOpen(false);
    };
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      if (rootRef.current?.contains(document.activeElement)) buttonRef.current?.focus();
      setOpen(false);
    };
    document.addEventListener('pointerdown', onPointerDown);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [open]);

  if (analytics.speakerCount === 0) {
    return null;
  }
  const summary = `${analytics.speakerCount === 1 ? '1 speaker' : `${analytics.speakerCount} speakers`} · ${
    analytics.interruptionCount === 1
      ? '1 interruption'
      : `${analytics.interruptionCount} interruptions`
  }`;

  return (
    // A button in the transcript's toolbar row rather than a row of its own (LUM-0092, LUM-0302):
    // the transcript is the hero of this tab, so the chart opens over it on demand.
    <div ref={rootRef} className="relative shrink-0">
      <button
        ref={buttonRef}
        type="button"
        className="lumen-interactive-hover inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] font-medium"
        style={{ color: 'var(--lumen-text-secondary)' }}
        aria-expanded={open}
        aria-controls={panelId}
        title={summary}
        onClick={() => setOpen((value) => !value)}
      >
        <svg
          className="h-3 w-3 shrink-0"
          viewBox="0 0 16 16"
          fill="currentColor"
          aria-hidden="true"
        >
          <path d="M2 13.25a.75.75 0 0 1 .75-.75h10.5a.75.75 0 0 1 0 1.5H2.75a.75.75 0 0 1-.75-.75ZM3 9.5a1 1 0 0 1 1-1h1a1 1 0 0 1 1 1V11H3V9.5Zm4-4a1 1 0 0 1 1-1h1a1 1 0 0 1 1 1V11H7V5.5Zm4 2a1 1 0 0 1 1-1h1a1 1 0 0 1 1 1V11h-3V7.5Z" />
        </svg>
        Insights
      </button>
      <section
        id={panelId}
        aria-label="Conversation insights"
        hidden={!open}
        className="lumen-popover-panel absolute right-0 top-full z-30 mt-1 max-h-[min(24rem,50vh)] w-72 max-w-[80vw] overflow-y-auto rounded-lg p-3"
      >
        <p className="text-[10px] lumen-tabular-nums" style={{ color: 'var(--lumen-text-muted)' }}>
          {summary}
        </p>
        <ul className="mt-2 space-y-1.5">
          {analytics.speakers.map((s) => {
            const pct = Math.round(s.talkTimeShare * 100);
            return (
              <li key={s.speakerId}>
                <div className="flex items-center justify-between gap-2 text-[11px]">
                  <span className="truncate" style={{ color: 'var(--lumen-text-secondary)' }}>
                    {nameFor(s.speakerId)}
                  </span>
                  <span
                    className="shrink-0 lumen-tabular-nums"
                    style={{ color: 'var(--lumen-text-muted)' }}
                  >
                    {pct}%
                  </span>
                </div>
                <div
                  className="mt-0.5 h-1.5 w-full overflow-hidden rounded-full"
                  style={{ background: 'var(--lumen-glass-border)' }}
                >
                  <div
                    className="h-full rounded-full"
                    style={{
                      width: `${pct}%`,
                      background: colorFor?.(s.speakerId) ?? 'var(--lumen-text-tertiary)',
                    }}
                    aria-hidden="true"
                  />
                </div>
                <p className="mt-0.5 text-[10px]" style={{ color: 'var(--lumen-text-tertiary)' }}>
                  {formatDurationMs(s.talkTimeMs)} · longest{' '}
                  {formatDurationMs(s.longestMonologueMs)}
                  {s.questionCount > 0
                    ? ` · ${s.questionCount === 1 ? '1 question' : `${s.questionCount} questions`}`
                    : ''}
                </p>
              </li>
            );
          })}
        </ul>
      </section>
    </div>
  );
}
