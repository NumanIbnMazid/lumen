import { describe, expect, it } from 'vitest';
import { SENTENCE_END, SENTENCE_TERMINATORS } from './transcriptTurns.js';

/**
 * LUM-0252. `SENTENCE_END` used to be `[.!?]`, so `isComplete` was permanently
 * false for every language that does not end a sentence with an ASCII full
 * stop. Those rows rendered as still being spoken, the paragraph never closed,
 * and row chunking had no boundary to break on.
 *
 * These cases are the regression guard: narrowing the class back to ASCII has
 * to fail loudly rather than quietly degrade one language at a time.
 */
describe('a sentence ends in every script Lumen transcribes', () => {
  const ENDS = [
    ['English', 'We shipped it.'],
    ['English question', 'Did we ship it?'],
    ['English exclamation', 'We shipped it!'],
    ['Bengali', 'তবে আপনি আমাকে বলতে চান।'],
    ['Hindi', 'हम इसे भेज दिया।'],
    ['Sanskrit double danda', 'इति॥'],
    ['Chinese', '我们发布了。'],
    ['Japanese', '出荷しました。'],
    ['Japanese fullwidth question', '本当に？'],
    ['Fullwidth exclamation', 'すごい！'],
    ['Arabic question', 'هل أرسلناه؟'],
    ['Urdu full stop', 'ہم نے اسے بھیج دیا۔'],
    ['Armenian', 'Մենք ուղարկեցինք։'],
    ['Ethiopic', 'ላክነው።'],
  ] as const;

  for (const [language, text] of ENDS) {
    it(`recognises ${language}`, () => {
      expect(SENTENCE_END.test(text), text).toBe(true);
    });
  }

  it('still allows a closing quote or bracket after the terminator', () => {
    expect(SENTENCE_END.test('He said "we shipped it."')).toBe(true);
    expect(SENTENCE_END.test('彼は「出荷しました。」')).toBe(true);
    expect(SENTENCE_END.test("Il a dit « nous l'avons envoyé. »")).toBe(true);
  });

  it('still allows trailing whitespace, which live rows carry', () => {
    expect(SENTENCE_END.test('We shipped it.   ')).toBe(true);
    expect(SENTENCE_END.test('চান।  ')).toBe(true);
  });
});

describe('a sentence that has not ended is not called complete', () => {
  const OPEN = [
    ['mid-clause English', 'We shipped it and'],
    ['trailing comma', 'তবে আপনি আমাকে বলতে চান,'],
    ['Bengali mid-word', 'আমি বলতে'],
    ['bare text', 'no punctuation at all'],
    ['empty', ''],
    ['whitespace only', '   '],
  ] as const;

  for (const [why, text] of OPEN) {
    it(`leaves ${why} open`, () => {
      expect(SENTENCE_END.test(text), text).toBe(false);
    });
  }

  /**
   * An ellipsis ends a sentence sometimes and trails off mid-thought at least
   * as often. Calling a trailing-off row complete is the same defect pointed
   * the other way, so it is deliberately not a terminator.
   */
  it('does not treat a trailing ellipsis as a finished sentence', () => {
    expect(SENTENCE_END.test('I was going to say…')).toBe(false);
    expect(SENTENCE_TERMINATORS).not.toContain('…');
  });

  /** A terminator mid-string is not a row ending. */
  it('only looks at the end of the row', () => {
    expect(SENTENCE_END.test('চান। তবে আপনি')).toBe(false);
    expect(SENTENCE_END.test('We shipped it. Then we')).toBe(false);
  });
});

describe('the terminator set itself', () => {
  it('is single code points, so the character class cannot silently break', () => {
    for (const terminator of SENTENCE_TERMINATORS) {
      expect([...terminator], terminator).toHaveLength(1);
    }
  });

  it('has no duplicates', () => {
    expect(new Set(SENTENCE_TERMINATORS).size).toBe(SENTENCE_TERMINATORS.length);
  });
});
