import { describe, expect, it } from 'vitest';
import { formatMinutes, formatPercentUsed, progressClass } from './format.js';

describe('format', () => {
  it('formats minutes as hours when >= 60', () => {
    expect(formatMinutes(60)).toBe('1 hr');
    expect(formatMinutes(480)).toBe('8 hr');
    expect(formatMinutes(45)).toBe('45 min');
  });

  it('computes usage percent capped at 100', () => {
    expect(formatPercentUsed(50, 100)).toBe(50);
    expect(formatPercentUsed(150, 100)).toBe(100);
    expect(formatPercentUsed(0, 0)).toBe(0);
  });

  it('maps progress severity', () => {
    expect(progressClass(50)).toBe('normal');
    expect(progressClass(80)).toBe('warn');
    expect(progressClass(95)).toBe('danger');
  });
});
