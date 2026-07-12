import { describe, expect, it } from 'vitest';
import { summarizeSpeechmaticsLanguages } from './language.js';

// Fixtures model the documented Speechmatics json-v2 shape: each recognized token
// carries a `language` (+ ASR `confidence`) on its first alternative, and LID
// failures surface at metadata.language_identification.error. See language.ts.
function token(language: string, confidence = 1): unknown {
  return { alternatives: [{ content: 'x', language, confidence }] };
}

describe('summarizeSpeechmaticsLanguages', () => {
  it('picks the dominant language and reports its share as confidence', () => {
    const raw = { results: [token('en'), token('en'), token('en'), token('bn')] };
    const out = summarizeSpeechmaticsLanguages(raw);
    expect(out.primaryLanguage).toBe('en');
    expect(out.languages[0]).toEqual({ language: 'en', confidence: 0.75 });
    expect(out.languages[1]).toEqual({ language: 'bn', confidence: 0.25 });
  });

  it('weights tokens by their confidence, not just count', () => {
    // 2 high-confidence bn tokens outweigh 3 low-confidence en tokens.
    const raw = {
      results: [
        token('bn', 0.9),
        token('bn', 0.9),
        token('en', 0.2),
        token('en', 0.2),
        token('en', 0.2),
      ],
    };
    const out = summarizeSpeechmaticsLanguages(raw);
    expect(out.primaryLanguage).toBe('bn');
  });

  it('gives a 50/50 code-switch a ~0.5 top share (below a typical gate → caller falls back)', () => {
    const raw = { results: [token('bn'), token('en'), token('bn'), token('en')] };
    const out = summarizeSpeechmaticsLanguages(raw);
    expect(out.languages).toHaveLength(2);
    expect(out.languages[0]?.confidence).toBeCloseTo(0.5, 5);
    // Deterministic tie-break by language code so the result is stable.
    expect(out.primaryLanguage).toBe('bn');
  });

  it('normalizes language codes (trim + lowercase) and merges duplicates', () => {
    const raw = { results: [token(' EN '), token('en'), token('En')] };
    const out = summarizeSpeechmaticsLanguages(raw);
    expect(out.languages).toEqual([{ language: 'en', confidence: 1 }]);
  });

  it('returns empty on a LID metadata error (LOW_CONFIDENCE / NO_SPEECH)', () => {
    const raw = {
      metadata: { language_identification: { error: 'LOW_CONFIDENCE' } },
      results: [token('en'), token('en')],
    };
    expect(summarizeSpeechmaticsLanguages(raw)).toEqual({ primaryLanguage: '', languages: [] });
  });

  it('returns empty when there are no usable tokens', () => {
    expect(summarizeSpeechmaticsLanguages({ results: [] })).toEqual({
      primaryLanguage: '',
      languages: [],
    });
    expect(
      summarizeSpeechmaticsLanguages({ results: [{ alternatives: [{ content: 'x' }] }] })
    ).toEqual({ primaryLanguage: '', languages: [] });
  });

  it('is defensive against malformed input', () => {
    for (const bad of [null, undefined, 42, 'nope', {}, { results: 'no' }]) {
      expect(summarizeSpeechmaticsLanguages(bad)).toEqual({ primaryLanguage: '', languages: [] });
    }
  });

  it('handles a dedicated-LID shape (one language per ranked alternative)', () => {
    // If Speechmatics returns ranked predictions rather than per-token tags, each
    // alternative carries a language; summing still yields a sensible ranking.
    const raw = {
      results: [
        {
          alternatives: [
            { language: 'bn', confidence: 0.94 },
            { language: 'hi', confidence: 0.05 },
          ],
        },
      ],
    };
    const out = summarizeSpeechmaticsLanguages(raw);
    expect(out.primaryLanguage).toBe('bn');
    expect(out.languages.map((l) => l.language)).toEqual(['bn', 'hi']);
  });
});
