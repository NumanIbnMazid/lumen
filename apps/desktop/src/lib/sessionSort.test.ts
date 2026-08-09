import { describe, expect, it } from 'vitest';
import type { SessionRow } from '../hooks/useSessions.js';
import {
  MEETING_QUERY_MAX_SCALARS,
  MEETING_TITLE_MAX_SCALARS,
  MEETING_TITLE_SORT_KEY_MAX_SCALARS,
  boundedMeetingQueryInput,
  boundedMeetingTitleInput,
  sessionNameSortKey,
} from './sessionNameCollation.js';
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
  it('uses one deterministic accent-insensitive Unicode order', () => {
    const unicodeRows = [
      row({ id: 'z', createdAt: 1, title: 'Zulu' }),
      row({ id: 'bn', createdAt: 1, title: 'বাংলা' }),
      row({ id: 'o', createdAt: 1, title: 'Ömega' }),
      row({ id: 'e', createdAt: 1, title: 'Éclair' }),
      row({ id: 'a-ring', createdAt: 1, title: 'ångström' }),
      row({ id: 'a', createdAt: 1, title: 'Alpha' }),
    ];

    expect(sortSessions(unicodeRows, 'name').map((session) => session.id)).toEqual([
      'a',
      'a-ring',
      'e',
      'o',
      'z',
      'bn',
    ]);
  });
  it('uses deterministic id ties when normalised names and dates match', () => {
    const tiedRows = [
      row({ id: 'a', createdAt: 1, title: 'Ångstrom' }),
      row({ id: 'z', createdAt: 1, title: 'angstrom' }),
    ];

    expect(sortSessions(tiedRows, 'name').map((session) => session.id)).toEqual(['z', 'a']);
  });
  it('lowercases each Unicode scalar without context-sensitive final-sigma drift', () => {
    const greekRows = [
      row({ id: 'z', createdAt: 1, title: 'ΟΣ' }),
      row({ id: 'a', createdAt: 1, title: 'Ος' }),
    ];

    expect(sortSessions(greekRows, 'name').map((session) => session.id)).toEqual(['a', 'z']);
  });
  it('uses SQLite-compatible ordinal id ties instead of locale ordering', () => {
    const tiedRows = ['a', 'A', 'a-1', 'a1', 'z', 'ä'].map((id) =>
      row({ id, createdAt: 1, title: 'Same title' })
    );

    expect(sortSessions(tiedRows, 'name').map((session) => session.id)).toEqual([
      'ä',
      'z',
      'a1',
      'a-1',
      'a',
      'A',
    ]);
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

describe('meeting history text bounds', () => {
  it('counts Unicode scalars rather than UTF-16 code units', () => {
    const astralTitle = boundedMeetingTitleInput('😀'.repeat(MEETING_TITLE_MAX_SCALARS + 1));
    const astralQuery = boundedMeetingQueryInput('𝄞'.repeat(MEETING_QUERY_MAX_SCALARS + 1));

    expect(Array.from(astralTitle)).toHaveLength(MEETING_TITLE_MAX_SCALARS);
    expect(Array.from(astralQuery)).toHaveLength(MEETING_QUERY_MAX_SCALARS);
  });

  it('bounds decomposition-heavy Unicode name keys before client-side sorting', () => {
    const key = sessionNameSortKey('\u{fdfa}'.repeat(MEETING_TITLE_MAX_SCALARS));
    expect(Array.from(key)).toHaveLength(MEETING_TITLE_SORT_KEY_MAX_SCALARS);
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
