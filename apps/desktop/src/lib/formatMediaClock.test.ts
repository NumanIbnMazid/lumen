import { describe, expect, it } from 'vitest';
import { formatMediaClock } from './formatMediaClock.js';

describe('formatMediaClock', () => {
  it('formats under one hour as m:ss', () => {
    expect(formatMediaClock(0)).toBe('0:00');
    expect(formatMediaClock(90)).toBe('1:30');
    expect(formatMediaClock(150)).toBe('2:30');
    expect(formatMediaClock(254)).toBe('4:14');
  });

  it('formats hours with h:mm:ss', () => {
    expect(formatMediaClock(3600)).toBe('1:00:00');
    expect(formatMediaClock(3665)).toBe('1:01:05');
    expect(formatMediaClock(7543)).toBe('2:05:43');
  });

  it('floors fractional seconds', () => {
    expect(formatMediaClock(119.99)).toBe('1:59');
    expect(formatMediaClock(-1)).toBe('0:00');
  });
});
