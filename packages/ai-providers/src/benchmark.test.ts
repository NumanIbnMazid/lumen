import { describe, expect, it } from 'vitest';
import {
  type BenchmarkFixture,
  buildReport,
  cer,
  editStats,
  graphemeTokens,
  normalizeTranscript,
  parseFixtureManifest,
  renderReportMarkdown,
  scoreFixture,
  wer,
  wordTokens,
} from './benchmark.js';

const NOW = 1_760_000_000_000;

describe('normalization + tokenization', () => {
  it('strips punctuation including the Bengali danda and collapses whitespace', () => {
    expect(normalizeTranscript('আমি ভালো আছি।  আপনি?')).toBe('আমি ভালো আছি আপনি');
    expect(wordTokens('Hello,   world!')).toEqual(['hello', 'world']);
  });

  it('returns empty token lists for empty/punctuation-only input, never [""]', () => {
    expect(wordTokens('')).toEqual([]);
    expect(wordTokens('।।!?')).toEqual([]);
    expect(graphemeTokens('')).toEqual([]);
  });

  it('counts Bengali consonant + vowel-sign as ONE grapheme', () => {
    // কি is ক (consonant) + ি (vowel sign) = 2 code points, 1 grapheme.
    expect(graphemeTokens('কি')).toEqual(['কি']);
    // আমি = আ + মি (ম + ি) → 2 graphemes.
    expect(graphemeTokens('আমি')).toHaveLength(2);
  });
});

describe('editStats', () => {
  it('is zero for identical sequences and for two empties', () => {
    expect(editStats(['a', 'b'], ['a', 'b']).rate).toBe(0);
    const empty = editStats([], []);
    expect(empty.rate).toBe(0);
    expect(empty.referenceLength).toBe(0);
  });

  it('counts pure insertions against an empty reference with a finite rate', () => {
    const s = editStats([], ['x', 'y']);
    expect(s.insertions).toBe(2);
    expect(s.rate).toBe(1); // errors / max(1, errors) — finite, honest ceiling
  });

  it('counts pure deletions against an empty hypothesis', () => {
    const s = editStats(['x', 'y'], []);
    expect(s.deletions).toBe(2);
    expect(s.rate).toBe(1);
  });

  it('separates substitutions, deletions, and insertions', () => {
    // ref: a b c → hyp: a x c d = 1 substitution + 1 insertion.
    const s = editStats(['a', 'b', 'c'], ['a', 'x', 'c', 'd']);
    expect(s.substitutions).toBe(1);
    expect(s.insertions).toBe(1);
    expect(s.deletions).toBe(0);
    expect(s.rate).toBeCloseTo(2 / 3);
  });
});

describe('wer/cer on Bengali and code-switching text', () => {
  it('scores a perfect Bengali hypothesis at 0', () => {
    const ref = 'আমি ভালো আছি';
    expect(wer(ref, 'আমি ভালো আছি।').rate).toBe(0); // punctuation-insensitive
    expect(cer(ref, 'আমি ভালো আছি').rate).toBe(0);
  });

  it('catches a single Bengali word substitution', () => {
    const s = wer('আমি ভালো আছি', 'আমি খারাপ আছি');
    expect(s.substitutions).toBe(1);
    expect(s.rate).toBeCloseTo(1 / 3);
  });

  it('CER over graphemes: dropping a vowel sign is one grapheme substitution', () => {
    // ক vs কি differ by the vowel sign only, but as graphemes that is one unit.
    const s = cer('কি', 'ক');
    expect(s.substitutions + s.deletions).toBe(1);
  });

  it('keeps code-switched English tokens as first-class words', () => {
    const ref = 'আমরা meeting শুরু করি';
    const hyp = 'আমরা মিটিং শুরু করি'; // vendor transliterated the English word
    const s = wer(ref, hyp);
    expect(s.substitutions).toBe(1);
    expect(s.referenceLength).toBe(4);
  });
});

describe('scoreFixture + buildReport', () => {
  const fixtures: BenchmarkFixture[] = [
    {
      id: 'bn-basic',
      language: 'bn',
      codeSwitching: false,
      reference: 'আমি ভালো আছি',
      hypothesis: 'আমি খারাপ আছি',
      vendorId: 'speechmatics',
    },
    {
      id: 'bn-en-switch',
      language: 'bn',
      codeSwitching: true,
      reference: 'আমরা meeting শুরু করি',
      hypothesis: 'আমরা মিটিং শুরু করি',
      vendorId: 'speechmatics',
      latencyMs: 900,
    },
    {
      id: 'en-clean',
      language: 'en',
      codeSwitching: false,
      reference: 'hello world',
      hypothesis: 'hello world',
      vendorId: 'assemblyai',
    },
  ];

  it('scores a fixture with a null DER placeholder and capture hooks', () => {
    const s = scoreFixture(fixtures[1] as BenchmarkFixture);
    expect(s.der).toBeNull();
    expect(s.latencyMs).toBe(900);
    expect(s.estCostUsd).toBeNull();
  });

  it('micro-averages overall and code-switching subsets and groups by vendor', () => {
    const report = buildReport(fixtures, NOW);
    expect(report.fixtureCount).toBe(3);
    // 1 word error over 3 ref words + 1 over 4 + 0 over 2 = 2/9 overall WER.
    expect(report.overall.wer).toBeCloseTo(2 / 9);
    expect(report.codeSwitching?.wer).toBeCloseTo(1 / 4);
    const sm = report.byVendor.find((v) => v.vendorId === 'speechmatics');
    expect(sm?.fixtureCount).toBe(2);
    const aai = report.byVendor.find((v) => v.vendorId === 'assemblyai');
    expect(aai?.wer).toBe(0);
  });

  it('reports null code-switching subset when no such fixtures exist', () => {
    const report = buildReport([fixtures[2] as BenchmarkFixture], NOW);
    expect(report.codeSwitching).toBeNull();
  });

  it('renders a markdown report with vendor and fixture tables', () => {
    const md = renderReportMarkdown(buildReport(fixtures, NOW));
    expect(md).toContain('| speechmatics | 2 |');
    expect(md).toContain('| bn-en-switch | bn | yes |');
    expect(md).toContain('Code-switching subset: WER');
  });
});

describe('parseFixtureManifest', () => {
  const valid = {
    id: 'f1',
    language: 'bn',
    codeSwitching: false,
    reference: 'আমি ভালো আছি',
    hypothesis: 'আমি ভাল আছি',
    vendorId: 'speechmatics',
  };

  it('parses a valid manifest and keeps optional capture fields', () => {
    const parsed = parseFixtureManifest(
      JSON.stringify([{ ...valid, latencyMs: 700, audioPath: 'a.wav' }])
    );
    expect(parsed).toHaveLength(1);
    expect(parsed[0]?.latencyMs).toBe(700);
    expect(parsed[0]?.audioPath).toBe('a.wav');
    expect(parsed[0]?.estCostUsd).toBeUndefined();
  });

  it('rejects non-JSON, non-array, and non-object entries with clear messages', () => {
    expect(() => parseFixtureManifest('nope')).toThrow(/not valid JSON/);
    expect(() => parseFixtureManifest('{}')).toThrow(/must be a JSON array/);
    expect(() => parseFixtureManifest('[42]')).toThrow(/fixture\[0\] must be an object/);
  });

  it('rejects missing/empty required strings and a missing codeSwitching flag', () => {
    expect(() => parseFixtureManifest(JSON.stringify([{ ...valid, hypothesis: '' }]))).toThrow(
      /fixture\[0\]\.hypothesis/
    );
    const { codeSwitching: _drop, ...noFlag } = valid;
    expect(() => parseFixtureManifest(JSON.stringify([noFlag]))).toThrow(
      /fixture\[0\]\.codeSwitching/
    );
  });
});
