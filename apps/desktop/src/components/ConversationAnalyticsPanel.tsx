import type { ConversationAnalytics } from '@lumen/core';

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
    <section className="rounded-lg px-2 py-2" aria-label="Conversation insights">
      <div className="mb-1.5 flex items-center justify-between gap-2">
        <p className="text-[11px] font-medium" style={{ color: 'var(--lumen-text-secondary)' }}>
          Conversation insights
        </p>
        <p className="text-[10px] lumen-tabular-nums" style={{ color: 'var(--lumen-text-muted)' }}>
          {analytics.speakerCount === 1 ? '1 speaker' : `${analytics.speakerCount} speakers`}
          {' · '}
          {analytics.interruptionCount === 1
            ? '1 interruption'
            : `${analytics.interruptionCount} interruptions`}
        </p>
      </div>
      <ul className="space-y-1.5">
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
    </section>
  );
}
