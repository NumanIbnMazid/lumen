import { describe, expect, it } from 'vitest';
import { formatRetentionWindow, retentionCountLabel, retentionTone } from './retention-view.js';

describe('retention-view (LUM-0041)', () => {
  it('formats a window as the largest whole unit', () => {
    expect(formatRetentionWindow(730)).toBe('2 years');
    expect(formatRetentionWindow(365)).toBe('1 year');
    expect(formatRetentionWindow(90)).toBe('3 months');
    expect(formatRetentionWindow(30)).toBe('1 month');
    expect(formatRetentionWindow(45)).toBe('45 days');
  });

  it('labels the past-retention count, or a dash when uncounted', () => {
    expect(retentionCountLabel(null)).toBe('—');
    expect(retentionCountLabel(0)).toBe('0');
    expect(retentionCountLabel(1234)).toBe('1,234');
  });

  it('tones amber for retention debt, green for clean, neutral for uncounted', () => {
    expect(retentionTone(5)).toBe('warn');
    expect(retentionTone(0)).toBe('success');
    expect(retentionTone(null)).toBe('neutral');
  });
});
