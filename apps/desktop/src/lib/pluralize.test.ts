import { describe, expect, it } from 'vitest';
import { pluralize } from './pluralize.js';

describe('pluralize', () => {
  it('uses the singular only for exactly 1', () => {
    expect(pluralize(1, 'recording')).toBe('1 recording');
    expect(pluralize(0, 'recording')).toBe('0 recordings');
    expect(pluralize(2, 'recording')).toBe('2 recordings');
  });

  it('honours an explicit plural for irregular nouns', () => {
    expect(pluralize(1, 'entry', 'entries')).toBe('1 entry');
    expect(pluralize(3, 'entry', 'entries')).toBe('3 entries');
  });
});
