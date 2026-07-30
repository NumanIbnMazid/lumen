#!/usr/bin/env node
/**
 * Offline A/B scorer for live-STT probe reports (LUM-0088).
 *
 * Consumes one or more `live-stt-probe.mjs --out` report JSONs (any mix of
 * vendors/runs) and emits a side-by-side WER/CER + latency table plus a plain
 * verdict line per dimension. Purely offline — the credentialed probe runs
 * stay explicitly owner-triggered; this script never touches the network.
 *
 *   node scripts/live-stt-score.mjs report-a.json report-b.json [--out table.md]
 */
import { readFileSync, writeFileSync } from 'node:fs';
import { basename } from 'node:path';

export function parseScoreArgs(argv) {
  const out = { reports: [], out: '' };
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg === '--') continue;
    if (arg === '--out') out.out = argv[++index] ?? '';
    else if (arg.startsWith('--')) throw new Error(`unknown argument: ${arg}`);
    else out.reports.push(arg);
  }
  if (out.reports.length === 0) throw new Error('at least one probe report JSON is required');
  return out;
}

function percentile(sortedValues, p) {
  if (sortedValues.length === 0) return null;
  const index = Math.min(sortedValues.length - 1, Math.round((sortedValues.length - 1) * p));
  return sortedValues[index];
}

/** Flattens probe reports into comparable rows. Pure. */
export function scoreReports(namedReports) {
  const rows = [];
  for (const { name, report } of namedReports) {
    for (const result of report.results ?? []) {
      const lags = [...(result.finalArrivalLagMs ?? [])].sort((a, b) => a - b);
      rows.push({
        source: name,
        vendor: result.vendor ?? 'unknown',
        model: result.model ?? '',
        status: result.status ?? 'unknown',
        wer: typeof result.wer === 'number' ? result.wer : null,
        cer: typeof result.cer === 'number' ? result.cer : null,
        partialRewrites: result.partialRevisions?.nonMonotonicRevisionCount ?? null,
        maxRetractedCharacters: result.partialRevisions?.maxRetractedCharacters ?? null,
        firstPartialMs: result.firstPartialMs ?? null,
        firstFinalMs: result.firstFinalMs ?? null,
        completionMs: result.completionMs ?? null,
        lagP50Ms: percentile(lags, 0.5),
        lagP90Ms: percentile(lags, 0.9),
        transcriptWords: (result.transcript ?? '').split(/\s+/).filter(Boolean).length,
      });
    }
  }
  return rows;
}

/** One-line verdicts: best WER and fastest stable final among passing rows. Pure. */
export function verdicts(rows) {
  const passed = rows.filter((row) => row.status === 'passed');
  const out = [];
  const withWer = passed.filter((row) => row.wer !== null);
  if (withWer.length > 0) {
    const best = withWer.reduce((a, b) => (b.wer < a.wer ? b : a));
    out.push(`accuracy: ${best.vendor} (WER ${best.wer.toFixed(3)})`);
  }
  const withFinal = passed.filter((row) => row.firstFinalMs !== null);
  if (withFinal.length > 0) {
    const best = withFinal.reduce((a, b) => (b.firstFinalMs < a.firstFinalMs ? b : a));
    out.push(`first stable final: ${best.vendor} (${best.firstFinalMs} ms)`);
  }
  return out;
}

const fmt = (value, digits = 0) =>
  value === null || value === undefined ? 'n/a' : digits ? value.toFixed(digits) : String(value);

export function renderMarkdown(rows, verdictLines) {
  const lines = [
    '| source | vendor | model | status | WER | CER | partial rewrites | max retracted chars | first partial (ms) | first final (ms) | completion (ms) | lag p50 (ms) | lag p90 (ms) | words |',
    '| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |',
  ];
  for (const row of rows) {
    lines.push(
      `| ${row.source} | ${row.vendor} | ${row.model || 'n/a'} | ${row.status} | ${fmt(row.wer, 3)} | ${fmt(row.cer, 3)} | ${fmt(row.partialRewrites)} | ${fmt(row.maxRetractedCharacters)} | ${fmt(row.firstPartialMs)} | ${fmt(row.firstFinalMs)} | ${fmt(row.completionMs)} | ${fmt(row.lagP50Ms)} | ${fmt(row.lagP90Ms)} | ${row.transcriptWords} |`
    );
  }
  if (verdictLines.length > 0) {
    lines.push('', ...verdictLines.map((line) => `**Best ${line}**`));
  }
  return `${lines.join('\n')}\n`;
}

function main() {
  const options = parseScoreArgs(process.argv.slice(2));
  const namedReports = options.reports.map((path) => ({
    name: basename(path).replace(/\.json$/, ''),
    report: JSON.parse(readFileSync(path, 'utf8')),
  }));
  const rows = scoreReports(namedReports);
  const table = renderMarkdown(rows, verdicts(rows));
  if (options.out) writeFileSync(options.out, table);
  process.stdout.write(table);
}

if (import.meta.url === `file://${process.argv[1]}`) {
  main();
}
