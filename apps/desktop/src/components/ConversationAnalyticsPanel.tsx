import type { ConversationAnalytics } from '@lumen/core';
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
  if (analytics.speakerCount === 0) {
    return null;
  }
  return (
    // Collapsed by default (LUM-0092): the transcript is the hero of this tab, so
    // the insights chart must not push it below the fold. The summary keeps the
    // headline stats visible; the per-speaker bars expand on demand. `<details>`
    // is natively keyboard-accessible.
    <details
      className="group rounded-lg px-2 py-1.5 [&_summary::-webkit-details-marker]:hidden"
      aria-label="Conversation insights"
    >
      <summary className="flex cursor-pointer list-none items-center justify-between gap-2">
        <span
          className="flex items-center gap-1 text-[11px] font-medium"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          <svg
            className="h-3 w-3 shrink-0 transition-transform group-open:rotate-90"
            viewBox="0 0 20 20"
            fill="currentColor"
            aria-hidden="true"
          >
            <path
              fillRule="evenodd"
              d="M7.21 14.77a.75.75 0 01.02-1.06L11.168 10 7.23 6.29a.75.75 0 111.04-1.08l4.5 4.25a.75.75 0 010 1.08l-4.5 4.25a.75.75 0 01-1.06-.02z"
              clipRule="evenodd"
            />
          </svg>
          Conversation insights
        </span>
        <span
          className="text-[10px] lumen-tabular-nums"
          style={{ color: 'var(--lumen-text-muted)' }}
        >
          {analytics.speakerCount === 1 ? '1 speaker' : `${analytics.speakerCount} speakers`}
          {' · '}
          {analytics.interruptionCount === 1
            ? '1 interruption'
            : `${analytics.interruptionCount} interruptions`}
        </span>
      </summary>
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
                {formatDurationMs(s.talkTimeMs)} · longest {formatDurationMs(s.longestMonologueMs)}
                {s.questionCount > 0
                  ? ` · ${s.questionCount === 1 ? '1 question' : `${s.questionCount} questions`}`
                  : ''}
              </p>
            </li>
          );
        })}
      </ul>
    </details>
  );
}
