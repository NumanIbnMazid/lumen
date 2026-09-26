import { describe, expect, it } from 'vitest';
import { formatRecordingClock } from './sessionFormat.js';
import { formatDuration, formatSessionDate } from './sessionFormat.js';

// Local wall-clock timestamp (month is 0-indexed). Building both `session` and
// `now` in local time keeps these assertions timezone-independent — only the
// relative calendar-day gap matters.
const at = (y: number, mo: number, d: number, h: number, min: number): number =>
  new Date(y, mo, d, h, min).getTime();

describe('formatDuration', () => {
  it('shows m:ss under an hour with zero-padded seconds', () => {
    expect(formatDuration(0)).toBe('—'); // zero-length reads as empty
    expect(formatDuration(5_000)).toBe('0:05');
    expect(formatDuration(65_000)).toBe('1:05');
    expect(formatDuration(59 * 60_000 + 59_000)).toBe('59:59');
  });

  it('switches to Hh Mm at or above one hour', () => {
    expect(formatDuration(60 * 60_000)).toBe('1h 0m');
    expect(formatDuration(90 * 60_000)).toBe('1h 30m');
    expect(formatDuration(25 * 60 * 60_000)).toBe('25h 0m'); // no 24h wrap
  });

  it('renders — for empty/nullish/NaN input', () => {
    expect(formatDuration(null)).toBe('—');
    expect(formatDuration(undefined)).toBe('—');
    expect(formatDuration(Number.NaN)).toBe('—');
  });
});

describe('formatSessionDate (calendar-day relative labels)', () => {
  it('labels a late-yesterday session "Yesterday" when viewed just after midnight', () => {
    // The bug this fixes: a rolling-24h diff (20 min) called this "Today".
    const session = at(2026, 5, 10, 23, 50);
    const now = at(2026, 5, 11, 0, 10);
    expect(formatSessionDate(session, now)).toMatch(/^Yesterday/);
  });

  it('labels the same calendar day "Today" even across a ~23h span', () => {
    const session = at(2026, 5, 11, 1, 0);
    const now = at(2026, 5, 11, 23, 30);
    expect(formatSessionDate(session, now)).toMatch(/^Today/);
  });

  it('labels the immediately previous calendar day "Yesterday"', () => {
    const session = at(2026, 5, 10, 9, 0);
    const now = at(2026, 5, 11, 9, 0);
    expect(formatSessionDate(session, now)).toMatch(/^Yesterday/);
  });

  it('falls back to a month/day label two or more days back', () => {
    const out = formatSessionDate(at(2026, 5, 8, 12, 0), at(2026, 5, 11, 12, 0));
    expect(out.startsWith('Today')).toBe(false);
    expect(out.startsWith('Yesterday')).toBe(false);
  });

  it('omits the year for a same-year date', () => {
    const out = formatSessionDate(at(2026, 9, 9, 12, 0), at(2026, 6, 12, 12, 0));
    expect(out).not.toMatch(/2026/);
  });

  it('includes the year for a prior-year date (no ambiguous bare month/day)', () => {
    // Oct 9 2025 viewed on Jul 12 2026 must not render as a bare "Oct 9".
    const out = formatSessionDate(at(2025, 9, 9, 12, 0), at(2026, 6, 12, 12, 0));
    expect(out).toMatch(/2025/);
  });
});

describe('exact recording clock', () => {
  it.each([
    [0, '00:00'],
    [999, '00:00'],
    [3599999, '59:59'],
    [3600000, '1:00:00'],
    [3661000, '1:01:01'],
    [90061000, '25:01:01'],
    [null, '—'],
    [undefined, '—'],
    [Number.NaN, '—'],
    [Number.POSITIVE_INFINITY, '—'],
    [-1, '—'],
  ])('formats %s without losing seconds or inventing a duration', (ms, expected) => {
    expect(formatRecordingClock(ms)).toBe(expected);
  });
});
