import { describe, expect, it } from 'vitest';

import {
  TRANSCRIPTION_LANGUAGE_AUTO_HINT,
  TRANSCRIPTION_LANGUAGE_OPTIONS,
} from './transcriptionLanguageOptions.js';

describe('TRANSCRIPTION_LANGUAGE_OPTIONS', () => {
  it('includes auto and english entries', () => {
    const values = TRANSCRIPTION_LANGUAGE_OPTIONS.map((o) => o.value);
    expect(values).toContain('auto');
    expect(values).toContain('en');
    expect(TRANSCRIPTION_LANGUAGE_OPTIONS[0]?.value).toBe('auto');
  });

  it('has unique values', () => {
    const values = TRANSCRIPTION_LANGUAGE_OPTIONS.map((o) => o.value);
    expect(new Set(values).size).toBe(values.length);
  });

  it('every option has a non-empty label', () => {
    for (const o of TRANSCRIPTION_LANGUAGE_OPTIONS) {
      expect(o.label.trim().length).toBeGreaterThan(0);
    }
  });
});

describe('TRANSCRIPTION_LANGUAGE_AUTO_HINT', () => {
  it('warns that auto is experimental', () => {
    expect(TRANSCRIPTION_LANGUAGE_AUTO_HINT.toLowerCase()).toContain('experimental');
  });
});
