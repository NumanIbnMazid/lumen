import { describe, expect, it } from 'vitest';
import type { SessionRow } from '../hooks/useSessions.js';
import { type SessionSortMode, sortSessions } from './sessionSort.js';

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
