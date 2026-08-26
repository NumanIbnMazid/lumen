import { type SessionRow, formatDuration } from '../hooks/useSessions.js';
import { fallbackMeetingTitle } from './meetingTitle.js';
import { compareSessionNameText, compareSessionOrdinalText } from './sessionNameCollation.js';

/**
 * Meeting-library sort modes. The competitor teardown flagged "can't sort by
 * date/name" (tl;dv, Otter) as a table-stakes gap — Lumen ships all four.
 */
export type SessionSortMode = 'newest' | 'oldest' | 'name' | 'longest';

export const SESSION_SORT_OPTIONS: ReadonlyArray<{ value: SessionSortMode; label: string }> = [
  { value: 'newest', label: 'Newest first' },
  { value: 'oldest', label: 'Oldest first' },
  { value: 'name', label: 'Name (A–Z)' },
  { value: 'longest', label: 'Longest first' },
];

function titleFor(s: SessionRow): string {
  return s.title ?? fallbackMeetingTitle(s.id);
}

/**
 * Pure, stable sort of the loaded sessions. Returns a NEW array (never mutates).
 * `newest` is the default and matches the server's reverse-chron order.
 * Ties fall back to createdAt-desc for determinism.
 */
export function sortSessions(sessions: SessionRow[], mode: SessionSortMode): SessionRow[] {
  const compareId = (a: SessionRow, b: SessionRow) => compareSessionOrdinalText(a.id, b.id);
  const byNewest = (a: SessionRow, b: SessionRow) => b.createdAt - a.createdAt || compareId(b, a);
  const withNewestTiebreak =
    (cmp: (a: SessionRow, b: SessionRow) => number) => (a: SessionRow, b: SessionRow) => {
      const primary = cmp(a, b);
      return primary !== 0 ? primary : byNewest(a, b);
    };
  const next = [...sessions];
  switch (mode) {
    case 'oldest':
      next.sort((a, b) => a.createdAt - b.createdAt || compareId(a, b));
      break;
    case 'name':
      next.sort(withNewestTiebreak((a, b) => compareSessionNameText(titleFor(a), titleFor(b))));
      break;
    case 'longest':
      next.sort(withNewestTiebreak((a, b) => (b.durationMs ?? 0) - (a.durationMs ?? 0)));
      break;
    default:
      next.sort(byNewest);
  }
  return next;
}

/** Re-exported for callers that render duration next to a sorted row. */
export { formatDuration };

/**
 * Participant-count label for enriched library rows (LUM-0034). "1 voice" /
 * "N voices"; returns null for 0 / null / undefined so callers omit the chip
 * entirely (e.g. legacy meetings with no persisted speaker rows) rather than
 * render a meaningless "0 voices".
 */
export function formatVoiceCount(count: number | null | undefined): string | null {
  if (count == null || count <= 0) return null;
  return `${count} ${count === 1 ? 'voice' : 'voices'}`;
}

/**
 * Human date bucket for library grouping (Today / Yesterday / This week /
 * This month / Earlier). Pure — `nowMs` is injected for testability. Buckets
 * are computed on local calendar boundaries, not rolling 24h windows.
 */
export function sessionDateBucket(createdAtMs: number, nowMs: number): string {
  const startOfDay = (ms: number) => {
    const d = new Date(ms);
    d.setHours(0, 0, 0, 0);
    return d.getTime();
  };
  const today = startOfDay(nowMs);
  const created = startOfDay(createdAtMs);
  const dayMs = 86_400_000;
  if (created >= today) return 'Today';
  if (created >= today - dayMs) return 'Yesterday';
  if (created >= today - 6 * dayMs) return 'This week';
  // Same calendar month as today.
  const now = new Date(nowMs);
  const c = new Date(createdAtMs);
  if (c.getFullYear() === now.getFullYear() && c.getMonth() === now.getMonth()) {
    return 'This month';
  }
  return 'Earlier';
}

/** Date grouping only makes sense for the chronological sort modes. */
export function sortIsChronological(mode: SessionSortMode): boolean {
  return mode === 'newest' || mode === 'oldest';
}

/**
 * True when any search/date filter is active. Drives the empty-state choice: a
 * filtered-to-empty library must show a "no results" state (with a way out),
 * NOT the first-run onboarding, so an existing library never reads as empty.
 * `query` is trimmed; blank date strings count as no filter.
 */
export function hasActiveSessionFilter(query: string, fromDate: string, toDate: string): boolean {
  return query.trim() !== '' || fromDate !== '' || toDate !== '';
}
