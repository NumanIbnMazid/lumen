import { describe, expect, it } from 'vitest';
import { safeTitleSlug } from './ExportMenu.js';

// The export filename stem must survive multilingual titles (Lumen is
// multilingual-first: Bengali/Chinese/Arabic/Hindi are required languages) while
// staying filesystem-safe. The old ASCII-only strip collapsed every non-Latin
// title to "session".

describe('safeTitleSlug', () => {
  it('keeps Latin titles, hyphenating spaces', () => {
    expect(safeTitleSlug('Weekly product sync')).toBe('Weekly-product-sync');
  });

  it('preserves non-Latin scripts instead of collapsing to "session"', () => {
    // Bengali (base consonants + combining vowel signs), Chinese, Arabic, Hindi.
    expect(safeTitleSlug('সাপ্তাহিক সিঙ্ক')).toBe('সাপ্তাহিক-সিঙ্ক');
    expect(safeTitleSlug('每周同步')).toBe('每周同步');
    expect(safeTitleSlug('اجتماع أسبوعي')).toBe('اجتماع-أسبوعي');
    expect(safeTitleSlug('साप्ताहिक बैठक')).toBe('साप्ताहिक-बैठक');
  });

  it('strips path separators and other unsafe / symbol chars', () => {
    expect(safeTitleSlug('a/b\\c:d*e?f"g<h>i|j')).toBe('abcdefghij');
    expect(safeTitleSlug('Standup 🎙️ 2026')).toBe('Standup-2026'); // emoji dropped
  });

  it('falls back to "session" when nothing survives, and caps length', () => {
    expect(safeTitleSlug('')).toBe('session');
    expect(safeTitleSlug('///')).toBe('session');
    expect(safeTitleSlug('🎉🎉🎉')).toBe('session');
    expect(safeTitleSlug('a'.repeat(100)).length).toBe(40);
  });
});
