#!/usr/bin/env node
//
// Local CI-parity gate — the executable half of `.rules/blocked-verification.mdc` §3.
//
// That protocol permits an owner-authorized merge when hosted CI cannot run at all, but only
// after "every gate the blocked workflow would have run was executed locally, at the merge
// commit, in a clean worktree". This script is that sentence, made runnable.
//
// Two properties matter more than convenience:
//
//   1. It runs in a detached `git worktree` at an explicit commit, never in the caller's
//      working tree. A file that exists on disk and was never committed cannot make it pass.
//      This repository has already shipped a ticket to "In Review" backed by nothing but an
//      uncommitted diff (LUM-0138); a working-tree run reproduces that failure exactly.
//   2. Its job table is cross-checked against `.github/workflows/pr.yml`. A substitute that
//      verifies less than the thing it substitutes for is worse than no substitute, so a
//      required job this script does not know about fails the run instead of narrowing it.
//
// The verdict vocabulary is deliberately not GitHub's. This never emits "CI passed".

import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));
const WORKFLOW = '.github/workflows/pr.yml';
const REPORT_SCHEMA = 'lumen.ci-parity/1';

export const VERDICT_PASS = 'local-parity-pass';
export const VERDICT_FAIL = 'local-parity-fail';

/**
 * The command set each required job runs, transcribed from `.github/workflows/pr.yml`.
 *
 * Keys are workflow job ids so the drift check can compare them directly with the `ci-pass`
 * job's `needs:` list. `setup` commands run once before the job commands and are not part of
 * the gate's pass/fail surface in their own right — but a failing setup still fails the job,
 * because CI would also have stopped there.
 *
 * `skipWhenMissing` mirrors the workflow's own presence test rather than inventing a
 * condition: the hosted Python jobs check for `apps/sidecar/pyproject.toml` and echo a skip
 * when it is absent, so this records `skipped` in exactly the same case.
 */
export const JOBS = {
  'check-version': {
    name: 'Version manifests in sync',
    commands: [['node', 'scripts/sync-app-version.mjs', '--check']],
  },
  'ticket-status': {
    name: 'Ticket status backed by merged code',
    commands: [
      ['node', '--test', 'scripts/check-ticket-status.test.mjs'],
      ['node', 'scripts/check-ticket-status.mjs'],
    ],
  },
  'ticket-issues': {
    name: 'Ticket has a GitHub issue',
    commands: [
      ['node', '--test', 'scripts/check-ticket-issues.test.mjs'],
      ['node', '--test', 'scripts/render-issue-body.test.mjs'],
      ['node', 'scripts/check-ticket-issues.mjs'],
    ],
  },
  'repository-rules': {
    name: 'Repository rules discoverable',
    commands: [
      ['node', 'scripts/check-repository-rules.mjs'],
      ['node', '--test', 'scripts/agents/agent-harness.test.mjs'],
      ['node', '--test', 'scripts/agents/disk-budget.test.mjs'],
      ['node', '--test', 'scripts/check-repository-privacy.test.mjs'],
      ['node', 'scripts/check-repository-privacy.mjs'],
    ],
  },
  'lint-ts': {
    name: 'Lint (TS)',
    setup: [['pnpm', 'install', '--frozen-lockfile']],
    commands: [
      ['pnpm', 'biome', 'check', '.'],
      ['pnpm', 'desktop:personal:test'],
    ],
  },
  typecheck: {
    name: 'Typecheck (TS)',
    commands: [['pnpm', 'typecheck']],
  },
  'test-ts': {
    name: 'Test (TS)',
    commands: [['pnpm', 'test', '--', '--coverage']],
  },
  'lint-rust': {
    name: 'Lint (Rust)',
    commands: [
      ['cargo', 'fmt', '--check'],
      ['cargo', 'clippy', '--workspace', '--all-targets'],
    ],
  },
  'test-rust': {
    name: 'Test (Rust)',
    commands: [['cargo', 'nextest', 'run', '--no-tests=pass']],
  },
  'lint-python': {
    name: 'Lint (Python)',
    skipWhenMissing: 'apps/sidecar/pyproject.toml',
    skipReason: 'apps/sidecar not in repo — hosted job skips too',
    cwd: 'apps/sidecar',
    setup: [
      ['uv', 'python', 'install', '3.11'],
      ['uv', 'sync', '--extra', 'dev'],
    ],
    commands: [['uv', 'run', 'ruff', 'check']],
  },
  'test-python': {
    name: 'Test (Python)',
    skipWhenMissing: 'apps/sidecar/pyproject.toml',
    skipReason: 'apps/sidecar not in repo — hosted job skips too',
    cwd: 'apps/sidecar',
    setup: [
      ['uv', 'python', 'install', '3.11'],
      ['uv', 'sync', '--extra', 'dev'],
    ],
    commands: [['uv', 'run', 'pytest', '--tb=short']],
  },
};

/**
 * Read the `needs:` list of the workflow's summary job.
 *
 * A dependency-free reader on purpose: this needs two facts out of one file whose shape is
 * fixed by GitHub, and `.rules/security-and-privacy.mdc` asks for the standard library before
 * a new dependency. It is deliberately strict — an unrecognised shape returns null so the
 * caller fails closed instead of guessing a job set.
 */
export function parseRequiredJobs(yaml, summaryJob = 'ci-pass') {
  const lines = yaml.split('\n');
  const header = new RegExp(`^  ${summaryJob}:\\s*$`);
  let i = lines.findIndex((line) => header.test(line));
  if (i === -1) return null;

  // Walk to `needs:` inside that job. A blank line or a comment is skippable; a new
  // top-level job (two-space indent, trailing colon) means the key is absent.
  let raw = null;
  for (i += 1; i < lines.length; i += 1) {
    const line = lines[i];
    if (/^\s*$/.test(line) || /^\s*#/.test(line)) continue;
    if (/^ {2}\S.*:\s*$/.test(line) || /^\S/.test(line)) return null;
    const match = /^ {4}needs:\s*(.*)$/.exec(line);
    if (!match) continue;
    raw = match[1];
    break;
  }
  if (raw === null) return null;

  // Three forms occur in practice: an inline `needs: [a, b]`, a block list of `- a` items,
  // and — the form this repository's own workflow uses — `needs:` with the bracketed list
  // starting on the next line. Find whichever one begins here.
  let buffer = raw.trim();
  let cursor = i;
  while (buffer === '' && cursor + 1 < lines.length) {
    cursor += 1;
    const next = lines[cursor];
    if (/^\s*$/.test(next) || /^\s*#/.test(next)) continue;
    buffer = next.trim();
  }
  if (buffer === '') return null;

  if (buffer.startsWith('[')) {
    while (!buffer.includes(']') && cursor + 1 < lines.length) {
      cursor += 1;
      buffer += ` ${lines[cursor].trim()}`;
    }
    if (!buffer.includes(']')) return null;
    const inner = buffer.slice(buffer.indexOf('[') + 1, buffer.lastIndexOf(']'));
    return inner
      .split(',')
      .map((entry) => entry.trim())
      .filter(Boolean);
  }

  const collected = [];
  for (let j = cursor; j < lines.length; j += 1) {
    const line = lines[j];
    if (/^\s*$/.test(line) || /^\s*#/.test(line)) continue;
    const item = /^\s+- (\S+)\s*$/.exec(line);
    if (!item) break;
    collected.push(item[1]);
  }
  return collected.length > 0 ? collected : null;
}

/**
 * Compare the workflow's required job set with this gate's table.
 *
 * Both directions matter. A job in CI but not here means the gate silently verifies less than
 * the workflow it stands in for — the exact false-green this file exists to prevent. A job
 * here but not in CI means the table is stale and its evidence describes a check nobody
 * requires, so the report would overstate coverage.
 */
export function evaluateDrift(requiredJobs, table = JOBS) {
  if (requiredJobs === null) {
    return {
      ok: false,
      reason: `could not read the required job list from ${WORKFLOW}`,
      missingFromGate: [],
      unknownToWorkflow: [],
    };
  }
  const required = new Set(requiredJobs);
  const known = new Set(Object.keys(table));
  const missingFromGate = [...required].filter((job) => !known.has(job)).sort();
  const unknownToWorkflow = [...known].filter((job) => !required.has(job)).sort();
  const ok = missingFromGate.length === 0 && unknownToWorkflow.length === 0;
  return {
    ok,
    reason: ok
      ? null
      : [
          missingFromGate.length > 0
            ? `${WORKFLOW} requires ${missingFromGate.join(', ')}, which this gate does not run`
            : null,
          unknownToWorkflow.length > 0
            ? `this gate runs ${unknownToWorkflow.join(', ')}, which ${WORKFLOW} no longer requires`
            : null,
        ]
          .filter(Boolean)
          .join('; '),
    missingFromGate,
    unknownToWorkflow,
  };
}

/**
 * The decisive line of a tool's output, for the report.
 *
 * Session 4 of the core-hardening arc lost half a day to `cargo test | tail` returning tail's
 * exit code and reporting a false green. Exit codes decide pass/fail here, but a human
 * reading the report needs the summary line, so both are recorded and neither substitutes for
 * the other.
 */
export function stripAnsi(output) {
  // Several of these tools colour their summary line even with FORCE_COLOR=0 (vitest and
  // biome both do). The escape sequences sit between the line start and the first word, so an
  // anchored pattern silently misses and the report falls back to whatever noise came last —
  // which is how the first real run recorded a stack-trace path as `test-ts` evidence.
  // biome-ignore lint/suspicious/noControlCharactersInRegex: matching ANSI escapes requires ESC
  return output.replace(/\[[0-9;]*[A-Za-z]/g, '');
}

export function summaryLine(output) {
  const clean = stripAnsi(output);
  const patterns = [
    /^test result:.*$/m,
    /^\s*Tests\s+\d+.*$/m,
    /^\s*Test Files\s+\d+.*$/m,
    /^\s*Summary \[.*$/m,
    /^# (pass|fail) \d+$/m,
    /^OK — .*$/m,
    /^Checked \d+ files? in .*$/m,
    /^\s*Tasks:\s+.*$/m,
  ];
  for (const pattern of patterns) {
    const hit = pattern.exec(clean);
    if (hit) return redactHome(hit[0].trim());
  }
  const lines = clean
    .split('\n')
    .map((line) => line.trim())
    .filter(Boolean);
  return lines.length > 0 ? redactHome(lines[lines.length - 1]).slice(0, 300) : '';
}

/**
 * The report is meant to be pasted into a PR (`.rules/blocked-verification.mdc`), and a failed
 * step's output carries absolute paths that name the person running it, so those read `~/…`.
 */
export function redactHome(line, home = homedir()) {
  return home.length > 1 ? line.split(`${home}/`).join('~/') : line;
}

/**
 * A test's failing status line, as cargo-nextest 0.9.143 prints it. A single try uses the long
 * names (`FAIL`, `FAIL + LEAK`, `LEAK-FAIL`, `TIMEOUT`, `SIGABRT`, `ABORT SIG 10`); a retried
 * test — `.config/nextest.toml` retries the timing-sensitive ones — gets a `TRY n` prefix and the
 * short names (`FL+LK`, `LKFAIL`, `TMT`, `ABRT`, `KILL`, `SEGV`, `SIG 10`). `PASS`, `LEAK`,
 * `FLAKY`, `SLOW` and `TERMINATING`/`TRMNTG` are not failures and are left out on purpose.
 */
const NEXTEST_FAILED =
  /^\s*(?:TRY \d+ )?(?:FAIL(?: \+ LEAK)?|FL\+LK|LEAK-FAIL|LKFAIL|TIMEOUT|TMT|SIG[A-Z]+|ABRT|KILL|SEGV|(?:ABORT )?SIG \d+) \[.*$/gm;

/**
 * After its `Summary [` line nextest lists each test that finally failed, once, with its last
 * try. The lines above also carry the failed tries of tests that then passed on a retry, so only
 * that list is read when the run printed one. An interrupted run (or `final-status-level =
 * "none"`) prints its summary with no list after it, and then the lines above are all there is.
 */
function nextestFinalList(clean) {
  let end = -1;
  for (const hit of clean.matchAll(/^\s*Summary \[.*$/gm)) end = hit.index + hit[0].length;
  if (end < 0) return clean;
  const list = clean.slice(end);
  return [...list.matchAll(NEXTEST_FAILED)].length > 0 ? list : clean;
}

/**
 * The tests a failed step names, for the report (LUM-0308). A summary line says a run failed;
 * without the failing test's name a flaky failure cannot be quarantined or fixed, and on
 * 2026-09-30 a Rust failure at a merge head was recorded only as "error: test run failed".
 * Covers nextest (see `NEXTEST_FAILED`), `cargo test` (`… FAILED`), vitest (`FAIL` and `×`
 * lines) and `node --test` (`not ok`). Capped, so a run that fails everything still writes a
 * small report.
 */
export function failureLines(output, cap = 40) {
  const clean = stripAnsi(output);
  const scans = [
    [nextestFinalList(clean), NEXTEST_FAILED],
    [clean, /^test \S+ \.\.\. FAILED$/gm],
    [clean, /^\s*(?:FAIL\s+\S.*|×\s+\S.*)$/gm],
    [clean, /^\s*not ok \d+ .*$/gm],
  ];
  const seen = new Set();
  const lines = [];
  for (const [text, pattern] of scans) {
    for (const hit of text.matchAll(pattern)) {
      const line = redactHome(hit[0].trim()).slice(0, 300);
      if (!seen.has(line)) {
        seen.add(line);
        lines.push(line);
      }
    }
  }
  return lines.slice(0, cap);
}

/** The last lines of a failed step's output, capped in count and width (LUM-0308). */
export function outputTail(output, count = 40) {
  return stripAnsi(output)
    .split('\n')
    .map((line) => redactHome(line.trimEnd()).slice(0, 300))
    .filter(Boolean)
    .slice(-count);
}

/** What a run on this machine provably did not cover. Recorded as data, never as prose. */
export function coverageGaps(env = process) {
  const nodeMajor = Number.parseInt(env.versions.node.split('.')[0], 10);
  const gaps = [
    {
      id: 'host-platform',
      detail: `ran on ${env.platform}/${env.arch}; the required jobs run on ubuntu-latest`,
      consequence: 'a Linux-only failure cannot be observed here',
    },
    {
      id: 'actions-mechanics',
      detail: 'workflow-level features are not emulated',
      consequence:
        'matrix legs, service containers, `if:` expressions and secret-dependent steps are unverified',
    },
    {
      id: 'tauri-system-libraries',
      detail:
        "the Rust jobs' apt-get webkit2gtk/gtk3/appindicator/rsvg/asound step has no local analogue",
      consequence: 'a Linux-only build break in those bindings cannot be observed here',
    },
  ];
  if (nodeMajor !== 20) {
    gaps.push({
      id: 'node-version',
      detail: `local Node is ${env.versions.node}; the workflow pins Node 20`,
      consequence: 'a version-specific runtime difference cannot be observed here',
    });
  }
  return gaps;
}

function git(args, cwd = ROOT) {
  return spawnSync('git', args, { cwd, encoding: 'utf8' });
}

/**
 * Environment for every gate command.
 *
 * `TURBO_FORCE` is load-bearing, not a tuning knob. A linked `git worktree` has a `.git` file
 * pointing at the primary worktree, and Turbo derives its cache root from git — so a worktree
 * created here resolves to the MAIN repository's `.turbo/cache`. Measured on this repository:
 * `pnpm typecheck` in a fresh worktree reported `Cached: 14 cached, 14 total >>> FULL TURBO`
 * in 163 ms and replayed captured output whose paths pointed at the main worktree, then took
 * 6.42 s with `Cached: 0 cached` once forced. A cache hit is not execution, so without this
 * the gate would certify a commit against work done in a different tree — the precise
 * false-green it exists to prevent.
 */
export const GATE_ENV = {
  CI: '1',
  FORCE_COLOR: '0',
  TURBO_FORCE: '1',
  TURBO_TELEMETRY_DISABLED: '1',
};

export function runCommand(command, cwd) {
  const started = Date.now();
  const result = spawnSync(command[0], command.slice(1), {
    cwd,
    encoding: 'utf8',
    shell: false,
    env: { ...process.env, ...GATE_ENV },
    maxBuffer: 64 * 1024 * 1024,
  });
  const output = `${result.stdout ?? ''}${result.stderr ?? ''}`;
  const exitCode = result.error ? null : result.status;
  const step = {
    command,
    exitCode,
    error: result.error ? `${result.error.code ?? 'spawn failed'}: ${result.error.message}` : null,
    durationMs: Date.now() - started,
    summary: summaryLine(output),
  };
  if (exitCode !== 0) {
    step.failures = failureLines(output);
    step.outputTail = outputTail(output);
  }
  return step;
}

function runJob(id, job, worktree) {
  if (job.skipWhenMissing && !existsSync(join(worktree, job.skipWhenMissing))) {
    return { id, name: job.name, status: 'skipped', reason: job.skipReason, steps: [] };
  }
  const cwd = job.cwd ? join(worktree, job.cwd) : worktree;
  const steps = [];
  for (const command of [...(job.setup ?? []), ...job.commands]) {
    const step = runCommand(command, cwd);
    steps.push(step);
    if (step.exitCode !== 0) {
      return { id, name: job.name, status: 'failed', reason: null, steps };
    }
  }
  return { id, name: job.name, status: 'passed', reason: null, steps };
}

function parseArgs(argv) {
  const args = { commit: 'HEAD', only: null, keepWorktree: false };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--commit') args.commit = argv[++i];
    else if (arg === '--only') args.only = (argv[++i] ?? '').split(',').filter(Boolean);
    else if (arg === '--keep-worktree') args.keepWorktree = true;
    else if (arg === '--help' || arg === '-h') args.help = true;
    else return { error: `unknown argument ${arg}` };
  }
  return args;
}

const USAGE = `usage: ci-parity.mjs [--commit <rev>] [--only <job,job>] [--keep-worktree]

Runs the required PR-check command set against a clean detached worktree of <rev>.
Implements step 3 of .rules/blocked-verification.mdc. Writes reports/ci-parity/<sha>.json.

This is not hosted CI. Read the report's coverageGaps before relying on it, and never
present its verdict as a passing GitHub check.`;

function main(argv) {
  const args = parseArgs(argv);
  if (args.error) {
    console.error(`ci-parity: ${args.error}\n\n${USAGE}`);
    return 2;
  }
  if (args.help) {
    console.log(USAGE);
    return 0;
  }

  const workflowPath = join(ROOT, WORKFLOW);
  if (!existsSync(workflowPath)) {
    console.error(`ci-parity: ${WORKFLOW} not found — cannot establish what CI requires.`);
    return 2;
  }
  const drift = evaluateDrift(parseRequiredJobs(readFileSync(workflowPath, 'utf8')));
  if (!drift.ok) {
    console.error(`ci-parity: FAIL CLOSED — job table has drifted from ${WORKFLOW}.`);
    console.error(`  ${drift.reason}`);
    console.error('  Update JOBS in scripts/ci-parity.mjs; a narrower gate must never pass.');
    return 2;
  }

  const revParse = git(['rev-parse', '--verify', `${args.commit}^{commit}`]);
  if (revParse.status !== 0) {
    console.error(`ci-parity: ${args.commit} is not a commit in this repository.`);
    return 2;
  }
  const sha = revParse.stdout.trim();

  const selected = args.only ?? Object.keys(JOBS);
  const unknown = selected.filter((id) => !(id in JOBS));
  if (unknown.length > 0) {
    console.error(`ci-parity: unknown job(s) ${unknown.join(', ')}`);
    return 2;
  }
  if (args.only) {
    console.log(
      `ci-parity: NOTE — running a subset (${selected.join(', ')}). A partial run can never satisfy
           .rules/blocked-verification.mdc §3, which requires every blocked gate.`
    );
  }

  const worktree = join(tmpdir(), `lumen-ci-parity-${sha.slice(0, 12)}`);
  rmSync(worktree, { recursive: true, force: true });
  const added = git(['worktree', 'add', '--detach', worktree, sha]);
  if (added.status !== 0) {
    console.error(`ci-parity: could not create a clean worktree at ${sha}:\n${added.stderr}`);
    return 2;
  }

  const startedAt = new Date().toISOString();
  const jobs = [];
  try {
    for (const id of selected) {
      process.stdout.write(`ci-parity: ${JOBS[id].name} … `);
      const result = runJob(id, JOBS[id], worktree);
      jobs.push(result);
      const detail = result.steps.at(-1)?.summary;
      console.log(
        `${result.status}${result.reason ? ` (${result.reason})` : detail ? ` — ${detail}` : ''}`
      );
    }
  } finally {
    if (!args.keepWorktree) {
      git(['worktree', 'remove', '--force', worktree]);
      rmSync(worktree, { recursive: true, force: true });
    }
  }

  const failed = jobs.filter((job) => job.status === 'failed');
  const report = {
    schema: REPORT_SCHEMA,
    verdict: failed.length === 0 && !args.only ? VERDICT_PASS : VERDICT_FAIL,
    partial: Boolean(args.only),
    commit: sha,
    workflow: WORKFLOW,
    requiredJobs: Object.keys(JOBS),
    startedAt,
    finishedAt: new Date().toISOString(),
    host: { platform: process.platform, arch: process.arch, node: process.versions.node },
    coverageGaps: coverageGaps(),
    jobs,
    disclaimer:
      'Local parity evidence for .rules/blocked-verification.mdc §3. This is not a hosted CI ' +
      'run and must never be presented as one. Merging on this evidence requires the owner ' +
      'authorization and follow-up re-run that protocol mandates.',
  };

  const reportDir = join(ROOT, 'reports', 'ci-parity');
  mkdirSync(reportDir, { recursive: true });
  const reportPath = join(reportDir, `${sha}.json`);
  writeFileSync(reportPath, `${JSON.stringify(report, null, 2)}\n`);

  console.log('');
  console.log(`ci-parity: verdict ${report.verdict} for ${sha}`);
  if (args.only) {
    console.log('ci-parity: partial run — verdict is FAIL by construction, not a gate result.');
  }
  for (const job of failed) {
    const step = job.steps.at(-1);
    console.log(`  failed: ${job.name} — ${step.command.join(' ')} → ${step.summary}`);
    for (const line of step.failures ?? []) console.log(`    ${line}`);
  }
  console.log(`ci-parity: report ${reportPath}`);
  console.log('ci-parity: this is not hosted CI — see coverageGaps in the report.');
  return report.verdict === VERDICT_PASS ? 0 : 1;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  process.exit(main(process.argv.slice(2)));
}
