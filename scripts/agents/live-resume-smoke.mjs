#!/usr/bin/env node

// Controlled fixture for LUM-0184's real watchdog lifecycle smoke. It is
// intentionally bound to one run id and cannot act as a general agent.

import { execFileSync, spawnSync } from 'node:child_process';
import { appendFileSync, existsSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

const expectedRunId = '20260730-watchdog-resume-smoke';
const repositoryRoot = resolve(import.meta.dirname, '../..');
const runDirectory = resolve(
  process.env.LUMEN_LIVE_SMOKE_RUN ?? 'reports/agent-runs/20260730-watchdog-resume-smoke'
);
const manifest = JSON.parse(readFileSync(resolve(runDirectory, 'manifest.json'), 'utf8'));
if (
  manifest.runId !== expectedRunId ||
  manifest.ticket !== 'LUM-0184' ||
  manifest.goal !==
    'Exercise the real watchdog provider-limit, cold-resume, verification, and completion path'
) {
  process.stderr.write('live smoke fixture is bound to the LUM-0184 watchdog smoke run\n');
  process.exit(64);
}

const prompt = readFileSync(0, 'utf8');
if (prompt.trim() === '') {
  process.stderr.write('watchdog did not deliver a prompt over stdin\n');
  process.exit(65);
}

const counterPath = resolve(runDirectory, '.live-smoke-counter');
const attempt = existsSync(counterPath) ? Number(readFileSync(counterPath, 'utf8').trim()) + 1 : 1;
writeFileSync(counterPath, `${attempt}\n`, { mode: 0o600 });
appendFileSync(
  resolve(runDirectory, 'budget.jsonl'),
  `${JSON.stringify({
    timestamp: new Date().toISOString(),
    unit: `live-smoke-attempt-${attempt}`,
    model: 'deterministic-fixture',
    approxTokens: 0,
    costUsd: 0,
  })}\n`
);

if (attempt === 1) {
  process.stderr.write('usage limit reached; resets in 0 minutes\n');
  process.exit(1);
}
if (attempt !== 2 || !prompt.startsWith('Resume run ')) {
  process.stderr.write('expected exactly one cold-resume attempt\n');
  process.exit(66);
}

const deliveredHead = execFileSync('git', ['rev-parse', 'HEAD'], {
  cwd: repositoryRoot,
  encoding: 'utf8',
}).trim();
writeFileSync(
  resolve(runDirectory, 'checkpoint.md'),
  `## Goal
Exercise the real watchdog provider-limit, cold-resume, verification, and completion path (LUM-0184)

## Done
- Commit ${deliveredHead}: controlled provider-limit and cold-resume smoke fixture

## In flight
(nothing)

## Not started
(nothing)

## Assumptions
- The fixture is intentionally bound to ${expectedRunId}.
- /usr/bin/true isolates watchdog lifecycle behavior from repository-wide gates.

## Resume here
The bounded smoke is complete. Inspect completion.json and both attempt logs.
`
);
appendFileSync(
  resolve(runDirectory, 'journal.md'),
  `${new Date().toISOString()} — attempt 2 received a cold-resume prompt over stdin after one classified provider-limit exit.\n`
);

const stateTool = resolve(repositoryRoot, 'scripts/agents/run-state.mjs');
for (const command of manifest.requiredVerification) {
  const result = spawnSync(
    process.execPath,
    [stateTool, 'verify', runDirectory, '--', ...command],
    { cwd: repositoryRoot, encoding: 'utf8' }
  );
  if (result.status !== 0) {
    process.stderr.write(result.stdout || result.stderr || 'verification failed\n');
    process.exit(result.status ?? 1);
  }
}
const completion = spawnSync(
  process.execPath,
  [
    stateTool,
    'complete',
    runDirectory,
    '--summary',
    'Observed one provider-limit exit, a cold resume over stdin, green verification, and durable completion.',
  ],
  { cwd: repositoryRoot, encoding: 'utf8' }
);
if (completion.status !== 0) {
  process.stderr.write(completion.stdout || completion.stderr || 'completion failed\n');
  process.exit(completion.status ?? 1);
}
