import { describe, expect, it } from 'vitest';
import type { SessionRow } from '../hooks/useSessions.js';
import {
  type SessionSortMode,
  formatVoiceCount,
  hasActiveSessionFilter,
  sessionDateBucket,
  sortSessions,
} from './sessionSort.js';

const row = (over: Partial<SessionRow> & Pick<SessionRow, 'id' | 'createdAt'>): SessionRow =>
  ({
    title: null,
    status: 'done',
    startedAt: null,
    endedAt: null,
    durationMs: null,
    segmentCount: 0,
    ...over,
  }) as SessionRow;

const rows: SessionRow[] = [
  row({ id: 'a', createdAt: 100, title: 'Zeta review', durationMs: 5000 }),
  row({ id: 'b', createdAt: 300, title: 'Alpha sync', durationMs: 1000 }),
  row({ id: 'c', createdAt: 200, title: 'mango standup', durationMs: 9000 }),
];

const ids = (mode: SessionSortMode) => sortSessions(rows, mode).map((r) => r.id);

describe('sortSessions', () => {
  it('newest first (default) by createdAt desc', () => {
    expect(ids('newest')).toEqual(['b', 'c', 'a']);
  });
  it('oldest first by createdAt asc', () => {
    expect(ids('oldest')).toEqual(['a', 'c', 'b']);
  });
  it('name A–Z, case-insensitive', () => {
    expect(ids('name')).toEqual(['b', 'c', 'a']); // Alpha, mango, Zeta
  });
  it('longest first by duration desc', () => {
    expect(ids('longest')).toEqual(['c', 'a', 'b']);
  });
  it('does not mutate the input array', () => {
    const before = rows.map((r) => r.id);
    sortSessions(rows, 'name');
    expect(rows.map((r) => r.id)).toEqual(before);
  });
});

describe('sessionDateBucket', () => {
  const now = new Date(2026, 6, 10, 15, 0, 0).getTime(); // Fri 2026-07-10 15:00 local
  const at = (y: number, m: number, d: number, h = 10) => new Date(y, m, d, h).getTime();

  it('buckets by local calendar boundaries', () => {
    expect(sessionDateBucket(at(2026, 6, 10, 9), now)).toBe('Today');
    expect(sessionDateBucket(at(2026, 6, 9), now)).toBe('Yesterday');
    expect(sessionDateBucket(at(2026, 6, 6), now)).toBe('This week'); // 4 days ago
    expect(sessionDateBucket(at(2026, 6, 1), now)).toBe('This month'); // same month, >6d
    expect(sessionDateBucket(at(2026, 5, 15), now)).toBe('Earlier'); // June
    expect(sessionDateBucket(at(2025, 6, 10), now)).toBe('Earlier'); // last year
  });
});

describe('hasActiveSessionFilter', () => {
  it('false when nothing is set (or only whitespace query)', () => {
    expect(hasActiveSessionFilter('', '', '')).toBe(false);
    expect(hasActiveSessionFilter('   ', '', '')).toBe(false);
  });
  it('true when a query or either date bound is set', () => {
    expect(hasActiveSessionFilter('standup', '', '')).toBe(true);
    expect(hasActiveSessionFilter('', '2026-07-01', '')).toBe(true);
    expect(hasActiveSessionFilter('', '', '2026-07-10')).toBe(true);
  });
});

describe('formatVoiceCount', () => {
  it('omits the label for 0 / null / undefined', () => {
    expect(formatVoiceCount(0)).toBeNull();
    expect(formatVoiceCount(null)).toBeNull();
    expect(formatVoiceCount(undefined)).toBeNull();
    expect(formatVoiceCount(-3)).toBeNull();
  });
  it('singular vs plural', () => {
    expect(formatVoiceCount(1)).toBe('1 voice');
    expect(formatVoiceCount(2)).toBe('2 voices');
    expect(formatVoiceCount(7)).toBe('7 voices');
  });
});
