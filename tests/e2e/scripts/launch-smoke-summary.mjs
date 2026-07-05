#!/usr/bin/env node
import { readFileSync, readdirSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(__dirname, '../../..');

function parseArgs(argv) {
  const args = {
    reportDir: path.join(root, 'reports', 'launch-smoke'),
    json: false,
    limit: 10,
  };
  for (let i = 2; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--json') args.json = true;
    else if (arg === '--dir') args.reportDir = path.resolve(argv[++i]);
    else if (arg === '--limit') args.limit = Number(argv[++i]);
  }
  return args;
}

export function summarizeReport(report) {
  const results = report.results ?? [];
  const blockers = results
    .filter((result) => result.status === 'fail')
    .map((result) => ({ id: result.id, error: result.error ?? 'failed' }));
  const warnings = results
    .filter((result) => result.status === 'warn')
    .map((result) => ({ id: result.id, error: result.error ?? 'warned' }));
  const skipped = results
    .filter((result) => result.status === 'skip')
    .map((result) => ({ id: result.id, detail: result.detail ?? 'skipped' }));
  return {
    startedAt: report.startedAt,
    durationMs: report.durationMs,
    config: report.config,
    summary: report.summary,
    blockers,
    warnings,
    skipped,
  };
}

export function loadReportSummaries(reportDir, limit = 10) {
  let files = [];
  try {
    files = readdirSync(reportDir)
      .filter((file) => /^launch-smoke-.*\.json$/.test(file))
      .sort()
      .reverse()
      .slice(0, limit);
  } catch {
    return [];
  }
  return files.map((file) => {
    const full = path.join(reportDir, file);
    return {
      file: path.relative(root, full),
      ...summarizeReport(JSON.parse(readFileSync(full, 'utf8'))),
    };
  });
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const args = parseArgs(process.argv);
  const summaries = loadReportSummaries(args.reportDir, args.limit);
  if (args.json) {
    console.log(JSON.stringify(summaries, null, 2));
  } else if (summaries.length === 0) {
    console.log('No launch smoke reports found. Run `pnpm smoke:launch` first.');
  } else {
    console.log('# Launch smoke evidence summary');
    for (const item of summaries) {
      const s = item.summary ?? {};
      console.log(
        `- ${item.startedAt} ${item.file}: pass=${s.pass ?? 0} warn=${s.warn ?? 0} skip=${s.skip ?? 0} fail=${s.fail ?? 0}`
      );
      for (const blocker of item.blockers) console.log(`  - FAIL ${blocker.id}: ${blocker.error}`);
      for (const warning of item.warnings) console.log(`  - WARN ${warning.id}: ${warning.error}`);
      for (const skipped of item.skipped) console.log(`  - SKIP ${skipped.id}: ${skipped.detail}`);
    }
  }
  if (summaries[0]?.summary?.fail > 0) process.exit(1);
}
