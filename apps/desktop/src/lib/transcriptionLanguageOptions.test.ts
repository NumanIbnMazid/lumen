import { describe, expect, it } from 'vitest';

import {
  TRANSCRIPTION_LANGUAGE_AUTO_HINT,
  TRANSCRIPTION_LANGUAGE_OPTIONS,
  languageLabel,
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

describe('languageLabel (LUM-0051)', () => {
  it('labels known codes, including the multilingual-first set', () => {
    expect(languageLabel('en')).toBe('English');
    expect(languageLabel('bn')).toBe('Bengali (বাংলা)');
    expect(languageLabel('hi')).toBe('Hindi (हिन्दी)');
  });

  it('is case-insensitive and matches the base tag (bn-BD → bn)', () => {
    expect(languageLabel('BN')).toBe('Bengali (বাংলা)');
    expect(languageLabel('bn-BD')).toBe('Bengali (বাংলা)');
  });

  it('renders auto as "Auto" and falls back for unknown/empty codes', () => {
    expect(languageLabel('auto')).toBe('Auto');
    expect(languageLabel('xx')).toBe('XX'); // unknown → upper-cased, never blank
    expect(languageLabel(null)).toBe('Unknown');
    expect(languageLabel(undefined)).toBe('Unknown');
  });
});
