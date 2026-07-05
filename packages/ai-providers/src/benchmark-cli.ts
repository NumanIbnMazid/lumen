/**
 * Offline benchmark scorer CLI (LUM-0032).
 *
 * Usage: tsx src/benchmark-cli.ts <manifest.json> [--out <dir>]
 *
 * Reads a fixtures manifest (see parseFixtureManifest), scores it with the
 * grapheme-aware WER/CER core, and writes report.json + report.md to --out
 * (default: alongside the manifest). Thin shell by design — all logic lives in
 * benchmark.ts where it is unit-tested; this file only does fs + argv.
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { buildReport, parseFixtureManifest, renderReportMarkdown } from './benchmark.js';

function main(argv: string[]): number {
  const args = argv.filter((a) => a !== '--');
  const manifestPath = args[0];
  if (!manifestPath || manifestPath.startsWith('--')) {
    console.error('usage: benchmark-cli <manifest.json> [--out <dir>]');
    return 2;
  }
  const outFlag = args.indexOf('--out');
  const outDir = resolve(
    outFlag >= 0 && args[outFlag + 1] ? (args[outFlag + 1] as string) : dirname(manifestPath)
  );
  const fixtures = parseFixtureManifest(readFileSync(resolve(manifestPath), 'utf8'));
  const report = buildReport(fixtures, Date.now());
  mkdirSync(outDir, { recursive: true });
  const jsonPath = join(outDir, 'report.json');
  const mdPath = join(outDir, 'report.md');
  writeFileSync(jsonPath, `${JSON.stringify(report, null, 2)}\n`);
  writeFileSync(mdPath, renderReportMarkdown(report));
  console.log(
    `scored ${report.fixtureCount} fixtures — overall WER ${(report.overall.wer * 100).toFixed(1)}% / CER ${(report.overall.cer * 100).toFixed(1)}%`
  );
  console.log(`wrote ${jsonPath}`);
  console.log(`wrote ${mdPath}`);
  return 0;
}

process.exit(main(process.argv.slice(2)));
