import { type SessionRow, formatDuration } from '../hooks/useSessions.js';
import { fallbackMeetingTitle } from './meetingTitle.js';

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
  return (s.title ?? fallbackMeetingTitle(s.id)).toLocaleLowerCase();
}

/**
 * Pure, stable sort of the loaded sessions. Returns a NEW array (never mutates).
 * `newest` is the default and matches the server's reverse-chron order.
 * Ties fall back to createdAt-desc for determinism.
 */
export function sortSessions(sessions: SessionRow[], mode: SessionSortMode): SessionRow[] {
  const byNewest = (a: SessionRow, b: SessionRow) => b.createdAt - a.createdAt;
  const withTiebreak =
    (cmp: (a: SessionRow, b: SessionRow) => number) => (a: SessionRow, b: SessionRow) => {
      const primary = cmp(a, b);
      return primary !== 0 ? primary : byNewest(a, b);
    };
  const next = [...sessions];
  switch (mode) {
    case 'oldest':
      next.sort(withTiebreak((a, b) => a.createdAt - b.createdAt));
      break;
    case 'name':
      next.sort(withTiebreak((a, b) => titleFor(a).localeCompare(titleFor(b))));
      break;
    case 'longest':
      next.sort(withTiebreak((a, b) => (b.durationMs ?? 0) - (a.durationMs ?? 0)));
      break;
    default:
      next.sort(byNewest);
  }
  return next;
}

/** Re-exported for callers that render duration next to a sorted row. */
export { formatDuration };
