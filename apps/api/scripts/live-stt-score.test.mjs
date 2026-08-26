import { describe, expect, it } from 'vitest';
import { parseScoreArgs, renderMarkdown, scoreReports, verdicts } from './live-stt-score.mjs';

function ledger(over = {}) {
  return {
    vendor: 'soniox',
    model: 'stt-rt-v5',
    status: 'passed',
    transcript: 'hello world from the probe',
    wer: 0.1,
    cer: 0.02,
    partialRevisions: {
      partialCount: 4,
      nonMonotonicRevisionCount: 2,
      maxRetractedCharacters: 16,
    },
    firstPartialMs: 900,
    firstFinalMs: 2_000,
    completionMs: 9_000,
    finalArrivalLagMs: [100, 200, 300, 400, 1_000],
    ...over,
  };
}

const reports = [
  {
    name: 'run-a',
    report: {
      results: [
        ledger(),
        ledger({ vendor: 'speechmatics', model: 'standard', wer: 0.05, firstFinalMs: 3_500 }),
      ],
    },
  },
  {
    name: 'run-b',
    report: {
      results: [
        ledger({ vendor: 'elevenlabs', wer: null, firstPartialMs: null, finalArrivalLagMs: [] }),
      ],
    },
  },
];

describe('live-stt-score', () => {
  it('requires at least one report and rejects unknown flags', () => {
    expect(() => parseScoreArgs([])).toThrow(/at least one/);
    expect(() => parseScoreArgs(['a.json', '--nope'])).toThrow(/unknown argument/);
    expect(parseScoreArgs(['a.json', 'b.json', '--out', 't.md'])).toEqual({
      reports: ['a.json', 'b.json'],
      out: 't.md',
    });
    expect(parseScoreArgs(['--', 'a.json', '--out', 't.md'])).toEqual({
      reports: ['a.json'],
      out: 't.md',
    });
  });

  it('flattens every result across reports with lag percentiles', () => {
    const rows = scoreReports(reports);
    expect(rows).toHaveLength(3);
    const soniox = rows.find((r) => r.vendor === 'soniox');
    expect(soniox).toMatchObject({
      source: 'run-a',
      lagP50Ms: 300,
      lagP90Ms: 1_000,
      cer: 0.02,
      partialRewrites: 2,
      maxRetractedCharacters: 16,
      transcriptWords: 5,
    });
    // Absent metrics degrade to null, never NaN.
    const eleven = rows.find((r) => r.vendor === 'elevenlabs');
    expect(eleven).toMatchObject({ wer: null, cer: 0.02, firstPartialMs: null, lagP50Ms: null });
  });

  it('names the accuracy and latency winners independently', () => {
    const lines = verdicts(scoreReports(reports));
    expect(lines.find((l) => l.startsWith('accuracy'))).toContain('speechmatics');
    expect(lines.find((l) => l.startsWith('first stable final'))).toContain('soniox');
  });

  it('ignores failed runs when picking winners', () => {
    const rows = scoreReports([
      {
        name: 'x',
        report: {
          results: [
            ledger({ vendor: 'fast-but-broken', status: 'failed', wer: 0.0, firstFinalMs: 1 }),
            ledger({ vendor: 'honest', wer: 0.2, firstFinalMs: 4_000 }),
          ],
        },
      },
    ]);
    const lines = verdicts(rows);
    expect(lines.join(' ')).not.toContain('fast-but-broken');
    expect(lines.find((l) => l.startsWith('accuracy'))).toContain('honest');
  });

  it('renders a complete markdown table with n/a for missing values', () => {
    const rows = scoreReports(reports);
    const table = renderMarkdown(rows, verdicts(rows));
    expect(table).toContain(
      '| run-a | soniox | stt-rt-v5 | passed | 0.100 | 0.020 | 2 | 16 | 900 | 2000 | 9000 | 300 | 1000 | 5 |'
    );
    expect(table).toContain('| run-b | elevenlabs |');
    expect(table).toContain('n/a');
    expect(table).toContain('**Best accuracy: speechmatics');
  });
});
