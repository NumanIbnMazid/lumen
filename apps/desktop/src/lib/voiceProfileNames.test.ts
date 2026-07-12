import { describe, expect, it } from 'vitest';
import { hasDuplicateProfileName } from './voiceProfileNames.js';

const profiles = [
  { id: 'a', name: 'Alex' },
  { id: 'b', name: 'Sam' },
  { id: 'c', name: '  Kai ' },
];

describe('hasDuplicateProfileName', () => {
  it('flags a collision with a different profile (case + whitespace insensitive)', () => {
    expect(hasDuplicateProfileName(profiles, 'b', 'Alex')).toBe(true);
    expect(hasDuplicateProfileName(profiles, 'b', 'alex')).toBe(true);
    expect(hasDuplicateProfileName(profiles, 'b', '  ALEX  ')).toBe(true);
    // 'Kai' is stored with surrounding whitespace — still a collision.
    expect(hasDuplicateProfileName(profiles, 'b', 'kai')).toBe(true);
  });

  it('does not flag renaming a profile to its own current name', () => {
    expect(hasDuplicateProfileName(profiles, 'a', 'Alex')).toBe(false);
    expect(hasDuplicateProfileName(profiles, 'a', 'alex')).toBe(false);
  });

  it('allows a genuinely unique name', () => {
    expect(hasDuplicateProfileName(profiles, 'a', 'Jordan')).toBe(false);
  });

  it('treats empty / whitespace names as non-duplicates (caller rejects them separately)', () => {
    expect(hasDuplicateProfileName(profiles, 'a', '')).toBe(false);
    expect(hasDuplicateProfileName(profiles, 'a', '   ')).toBe(false);
  });
});
