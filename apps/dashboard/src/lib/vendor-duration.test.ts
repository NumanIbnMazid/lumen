import { describe, expect, it } from 'vitest';
import {
  formatDurationSeconds,
  parseDurationToSeconds,
  parseOptionalHoursToSeconds,
} from './vendor-duration.js';

describe('parseDurationToSeconds', () => {
  it('parses H:M:S', () => {
    expect(parseDurationToSeconds('32:28:03')).toBe(32 * 3600 + 28 * 60 + 3);
  });

  it('parses decimal hours', () => {
    expect(parseDurationToSeconds('1.01')).toBe(Math.round(1.01 * 3600));
  });
});

describe('formatDurationSeconds', () => {
  it('formats seconds as H:M:S', () => {
    expect(formatDurationSeconds(32 * 3600 + 28 * 60 + 3)).toBe('32:28:03');
  });
});

describe('parseOptionalHoursToSeconds', () => {
  it('returns null for empty', () => {
    expect(parseOptionalHoursToSeconds('')).toBeNull();
  });

  it('converts hours', () => {
    expect(parseOptionalHoursToSeconds('2')).toBe(7200);
  });
});
