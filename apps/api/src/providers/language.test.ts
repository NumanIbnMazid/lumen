import { describe, expect, it, vi } from 'vitest';
import { HttpSpeechmaticsLanguageDetector, summarizeSpeechmaticsLanguages } from './language.js';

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

/**
 * LUM-0153 — `HttpSpeechmaticsLanguageDetector` had the same `config`-as-Blob defect as
 * `batch.ts` and, unlike it, had **zero** coverage: reverting the fix left every test in
 * this file green. A defect fixed without a test that fails on the original bug is a
 * defect waiting to be re-introduced by the next tidy-up.
 *
 * As in `batch.test.ts`, assertions are on the serialized multipart **wire bytes**.
 * `FormData.get()` returns the value whether it is a string or a Blob, so an assertion
 * at that level passes on the broken code.
 */
describe('HttpSpeechmaticsLanguageDetector multipart encoding', () => {
  async function partsOf(form: FormData) {
    const res = new Response(form);
    const boundary = /boundary=(?:"([^"]+)"|([^;]+))/i.exec(res.headers.get('content-type') ?? '');
    const b = boundary?.[1] ?? boundary?.[2];
    if (!b) throw new Error('no multipart boundary');
    return (await res.text())
      .split(`--${b}`)
      .map((chunk) => chunk.replace(/^\r\n/, '').replace(/\r\n$/, ''))
      .filter((chunk) => chunk.length > 0 && chunk !== '--')
      .map((chunk) => {
        const sep = chunk.indexOf('\r\n\r\n');
        const head = sep === -1 ? chunk : chunk.slice(0, sep);
        const disposition = /content-disposition:([^\r\n]*)/i.exec(head)?.[1] ?? '';
        return {
          name: /\bname="([^"]*)"/i.exec(disposition)?.[1] ?? '',
          isFilePart: /\bfilename="([^"]*)"/i.test(disposition),
          body: sep === -1 ? '' : chunk.slice(sep + 4),
        };
      });
  }

  it('sends `config` as a plain form field and `data_file` as a file', async () => {
    const calls: FormData[] = [];
    const fetchMock = vi.fn(async (url: string | URL, init?: RequestInit) => {
      if (init?.method === 'POST') {
        calls.push(init.body as FormData);
        return new Response(JSON.stringify({ id: 'lid-1' }), { status: 201 });
      }
      if (String(url).includes('/transcript')) {
        return new Response(JSON.stringify({ results: [token('bn')] }), { status: 200 });
      }
      return new Response(JSON.stringify({ job: { status: 'done' } }), { status: 200 });
    });
    vi.stubGlobal('fetch', fetchMock);
    try {
      await new HttpSpeechmaticsLanguageDetector(
        'k-not-a-real-credential',
        'eu1',
        1
      ).detectLanguage({
        audio: new Uint8Array([1, 2, 3, 4]),
        context: { userId: 'u', meetingId: 'm' },
      });
      const parts = await partsOf(calls[0] as FormData);
      const config = parts.find((p) => p.name === 'config');
      // A Blob value produces `filename="blob"` and Speechmatics answers
      // `422 {"code":602,"message":"config in formData is required"}`.
      expect(config?.isFilePart).toBe(false);
      expect(() => JSON.parse(config?.body ?? '')).not.toThrow();
      expect(parts.find((p) => p.name === 'data_file')?.isFilePart).toBe(true);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it('refuses empty audio without calling the vendor', async () => {
    const fetchMock = vi.fn();
    vi.stubGlobal('fetch', fetchMock);
    try {
      await expect(
        new HttpSpeechmaticsLanguageDetector('k', 'eu1', 1).detectLanguage({
          audio: new Uint8Array(),
          context: { userId: 'u', meetingId: 'm' },
        })
      ).rejects.toThrow(/language-detect audio is empty/);
      expect(fetchMock).not.toHaveBeenCalled();
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
