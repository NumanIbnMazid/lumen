import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

import {
  GATE_ENV,
  JOBS,
  VERDICT_FAIL,
  VERDICT_PASS,
  coverageGaps,
  evaluateDrift,
  failureLines,
  outputTail,
  parseRequiredJobs,
  redactHome,
  runCommand,
  stripAnsi,
  summaryLine,
} from './ci-parity.mjs';

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));
const WORKFLOW = readFileSync(resolve(ROOT, '.github/workflows/pr.yml'), 'utf8');
const GATE = resolve(ROOT, 'scripts/ci-parity.mjs');

/** Invoke the CLI itself. The refusals below happen before any worktree is created, so these
 * stay fast — but they are the only tests that cover the exit code a caller actually gates on,
 * and this repository has already been burned once by trusting a pipeline's exit status. */
const runGate = (...args) =>
  spawnSync(process.execPath, [GATE, ...args], { cwd: ROOT, encoding: 'utf8' });

test('the gate knows exactly the jobs the real workflow requires', () => {
  const required = parseRequiredJobs(WORKFLOW);
  assert.ok(Array.isArray(required), 'ci-pass needs: must be readable from the live workflow');
  const drift = evaluateDrift(required);
  assert.equal(
    drift.ok,
    true,
    `gate table has drifted from .github/workflows/pr.yml: ${drift.reason}`
  );
});

test('parseRequiredJobs reads the inline list form', () => {
  const yaml = [
    'jobs:',
    '  lint:',
    '    runs-on: ubuntu-latest',
    '  ci-pass:',
    '    needs: [lint, typecheck, test]',
    '    runs-on: ubuntu-latest',
  ].join('\n');
  assert.deepEqual(parseRequiredJobs(yaml), ['lint', 'typecheck', 'test']);
});

test('parseRequiredJobs reads an inline list wrapped over several lines', () => {
  const yaml = [
    'jobs:',
    '  ci-pass:',
    '    needs:',
    '      [',
    '        lint,',
    '        typecheck,',
    '      ]',
  ].join('\n');
  assert.deepEqual(parseRequiredJobs(yaml), ['lint', 'typecheck']);
});

test('parseRequiredJobs reads the block list form', () => {
  const yaml = ['jobs:', '  ci-pass:', '    needs:', '      - lint', '      - test'].join('\n');
  assert.deepEqual(parseRequiredJobs(yaml), ['lint', 'test']);
});

test('parseRequiredJobs returns null rather than guessing', () => {
  // Every one of these must fail closed: evaluateDrift turns null into a refusal to run,
  // which is the whole point — a gate that cannot read what CI requires must not claim parity.
  assert.equal(parseRequiredJobs('jobs:\n  lint:\n    runs-on: x\n'), null, 'no summary job');
  assert.equal(
    parseRequiredJobs('jobs:\n  ci-pass:\n    runs-on: x\n'),
    null,
    'summary job without needs:'
  );
  assert.equal(
    parseRequiredJobs('jobs:\n  ci-pass:\n  lint:\n    needs: [a]\n'),
    null,
    'needs: belongs to a later job, not the summary job'
  );
  assert.equal(
    parseRequiredJobs('jobs:\n  ci-pass:\n    needs: [lint,\n'),
    null,
    'unterminated inline list'
  );
  assert.equal(parseRequiredJobs('jobs:\n  ci-pass:\n    needs:\n'), null, 'empty block list');
});

test('parseRequiredJobs ignores comments and blank lines before needs:', () => {
  const yaml = [
    'jobs:',
    '  ci-pass:',
    '',
    '    # every required leg feeds this summary',
    '    needs: [lint]',
  ].join('\n');
  assert.deepEqual(parseRequiredJobs(yaml), ['lint']);
});

test('a required job the gate cannot run fails closed', () => {
  const drift = evaluateDrift([...Object.keys(JOBS), 'lint-swift']);
  assert.equal(drift.ok, false);
  assert.deepEqual(drift.missingFromGate, ['lint-swift']);
  assert.match(drift.reason, /lint-swift/);
  assert.match(drift.reason, /does not run/);
});

test('a gate job the workflow dropped also fails closed', () => {
  const drift = evaluateDrift(Object.keys(JOBS).filter((job) => job !== 'typecheck'));
  assert.equal(drift.ok, false);
  assert.deepEqual(drift.unknownToWorkflow, ['typecheck']);
  assert.match(drift.reason, /no longer requires/);
});

test('an unreadable workflow fails closed instead of running an assumed set', () => {
  const drift = evaluateDrift(null);
  assert.equal(drift.ok, false);
  assert.match(drift.reason, /could not read the required job list/);
});

test('the Python jobs skip on exactly the condition the hosted jobs test', () => {
  // The hosted jobs branch on `apps/sidecar/pyproject.toml`; if this ever diverges, a local
  // run would silently claim coverage the workflow does not have, or vice versa.
  for (const id of ['lint-python', 'test-python']) {
    assert.equal(JOBS[id].skipWhenMissing, 'apps/sidecar/pyproject.toml');
    assert.match(WORKFLOW, /apps\/sidecar\/pyproject\.toml/);
  }
});

test('the gate runs the Clippy invocation CI runs, not the looser local one', () => {
  // scripts/verify.sh uses `cargo clippy -- -D warnings` over default targets. CI uses
  // --workspace --all-targets, which covers test and bench targets too. A parity gate that
  // used verify.sh's form would verify less than the check it stands in for.
  const clippy = JOBS['lint-rust'].commands.find((command) => command[1] === 'clippy');
  assert.deepEqual(clippy, ['cargo', 'clippy', '--workspace', '--all-targets']);
  assert.match(WORKFLOW, /cargo clippy --workspace --all-targets/);
});

test('the gate runs the board-guard tests, which the prose protocol omitted', () => {
  const commands = [...JOBS['ticket-status'].commands, ...JOBS['ticket-issues'].commands].map(
    (command) => command.join(' ')
  );
  assert.ok(commands.includes('node --test scripts/check-ticket-status.test.mjs'));
  assert.ok(commands.includes('node --test scripts/check-ticket-issues.test.mjs'));
  assert.ok(commands.includes('node --test scripts/render-issue-body.test.mjs'));
});

test('every job command is an argument array, never a shell string', () => {
  for (const [id, job] of Object.entries(JOBS)) {
    for (const command of [...(job.setup ?? []), ...job.commands]) {
      assert.ok(Array.isArray(command), `${id} command must be an array`);
      assert.ok(command.length > 0, `${id} command must not be empty`);
      for (const part of command) {
        assert.equal(typeof part, 'string', `${id} command parts must be strings`);
        assert.ok(!/[;&|><`$]/.test(part), `${id} must not smuggle shell syntax: ${part}`);
      }
    }
  }
});

test('summaryLine finds the decisive line, not the last line of noise', () => {
  assert.equal(
    summaryLine('   Compiling lumen\nwarning: unused\ntest result: ok. 947 passed; 0 failed\n'),
    'test result: ok. 947 passed; 0 failed'
  );
  assert.equal(
    summaryLine('stdout noise\n Test Files  211 passed | 1 skipped (212)\n more noise\n'),
    'Test Files  211 passed | 1 skipped (212)'
  );
  assert.equal(
    summaryLine('OK — 182 tickets checked, every new one names its issue.\n'),
    'OK — 182 tickets checked, every new one names its issue.'
  );
});

test('a commit that does not exist is refused before any work happens', () => {
  const result = runGate('--commit', 'deadbeefdeadbeefdeadbeefdeadbeefdeadbeef');
  assert.equal(result.status, 2, 'a refusal must not share an exit code with a gate result');
  assert.match(result.stderr, /is not a commit in this repository/);
  assert.doesNotMatch(result.stdout, /verdict/, 'no verdict may be reported for work not done');
});

test('an unknown job is refused rather than quietly narrowing the run', () => {
  const result = runGate('--only', 'lint-swift');
  assert.equal(result.status, 2);
  assert.match(result.stderr, /unknown job\(s\) lint-swift/);
});

test('an unknown argument is refused instead of being ignored', () => {
  const result = runGate('--bogus');
  assert.equal(result.status, 2);
  assert.match(result.stderr, /unknown argument --bogus/);
  assert.match(result.stderr, /usage: ci-parity/);
});

test('--help succeeds and says plainly that this is not hosted CI', () => {
  const result = runGate('--help');
  assert.equal(result.status, 0);
  assert.match(result.stdout, /not hosted CI/);
});

test('a cache hit can never stand in for execution', () => {
  // A linked worktree shares the primary worktree's .turbo/cache, so an unforced turbo task
  // replays a run from a different tree instead of verifying this commit. Measured: 163 ms and
  // `14 cached` unforced, 6.42 s and `0 cached` forced. If this assertion is ever relaxed, the
  // gate certifies work it did not do.
  assert.equal(GATE_ENV.TURBO_FORCE, '1');
  assert.equal(GATE_ENV.CI, '1');
});

test('summaryLine sees through the colour codes these tools emit anyway', () => {
  // vitest and biome colour their summary line despite FORCE_COLOR=0. The first real gate run
  // recorded a stack-trace path as `test-ts` evidence for exactly this reason.
  const esc = String.fromCharCode(27);
  const coloured = `noise\n ${esc}[2mTests${esc}[22m  1789 passed | 1 skipped ${esc}[0m\ntrailing junk`;
  assert.equal(summaryLine(coloured), 'Tests  1789 passed | 1 skipped');
  assert.equal(stripAnsi(`${esc}[32mok${esc}[0m`), 'ok');
  assert.equal(stripAnsi('no escapes here'), 'no escapes here');
});

test('summaryLine recognises the biome summary the lint job ends on', () => {
  assert.equal(
    summaryLine('some diagnostic\nChecked 412 files in 380ms. No fixes applied.\n'),
    'Checked 412 files in 380ms. No fixes applied.'
  );
});

test('summaryLine does not mistake prose for a vitest summary', () => {
  // The old pattern was `^\s*Tests\s+.*$`, which matches a sentence starting with "Tests".
  assert.equal(
    summaryLine('Tests are documented in CONTRIBUTING.md\n'),
    'Tests are documented in CONTRIBUTING.md'
  );
  assert.equal(
    summaryLine('Tests are documented in CONTRIBUTING.md\n Tests  5 passed\n'),
    'Tests  5 passed'
  );
});

test('summaryLine degrades to the last real line and never returns undefined', () => {
  assert.equal(summaryLine('only one line\n'), 'only one line');
  assert.equal(summaryLine('\n\n  \n'), '');
  assert.equal(summaryLine(''), '');
});

test('coverage gaps always name the platform difference and the unemulated mechanics', () => {
  const gaps = coverageGaps({ platform: 'darwin', arch: 'arm64', versions: { node: '20.11.0' } });
  const ids = gaps.map((gap) => gap.id);
  assert.ok(ids.includes('host-platform'));
  assert.ok(ids.includes('actions-mechanics'));
  assert.ok(ids.includes('tauri-system-libraries'));
  assert.ok(!ids.includes('node-version'), 'Node 20 matches the workflow, so it is not a gap');
  for (const gap of gaps) {
    assert.ok(gap.detail && gap.consequence, `${gap.id} must state both the fact and its effect`);
  }
});

test('a Node major other than the workflow pin is recorded as a gap', () => {
  const gaps = coverageGaps({ platform: 'darwin', arch: 'arm64', versions: { node: '26.5.0' } });
  const nodeGap = gaps.find((gap) => gap.id === 'node-version');
  assert.ok(nodeGap, 'a mismatched Node major must be declared, not silently accepted');
  assert.match(nodeGap.detail, /26\.5\.0/);
});

test('the verdict vocabulary cannot be mistaken for a hosted CI result', () => {
  // The protocol's whole risk is a local run being reported as a green check, so the verdict
  // must not collide with GitHub's own conclusion vocabulary that a reader would recognise.
  for (const verdict of [VERDICT_PASS, VERDICT_FAIL]) {
    assert.match(verdict, /^local-parity-/);
    assert.ok(
      !/^(success|failure|passing|passed|green|neutral)$/i.test(verdict),
      `${verdict} must not read as a GitHub conclusion`
    );
  }
  assert.notEqual(VERDICT_PASS, VERDICT_FAIL);
});

test('a failed nextest run names its failing test and keeps an indented summary (LUM-0308)', () => {
  const output = [
    '   Compiling lumen v1.0.0',
    '        PASS [   0.004s] lumen speaker_engine::a',
    '        FAIL [   0.123s] lumen speaker_engine::live_rows::runtime::tests::a_flaky_one',
    '──── STDOUT: lumen speaker_engine::live_rows::runtime::tests::a_flaky_one',
    "thread 'x' panicked at src/a.rs:1:1:",
    '------------',
    '     Summary [  28.001s] 2071 tests run: 2070 passed, 1 failed, 72 skipped',
    '        FAIL [   0.123s] lumen speaker_engine::live_rows::runtime::tests::a_flaky_one',
    'error: test run failed',
  ].join('\n');
  assert.deepEqual(failureLines(output), [
    'FAIL [   0.123s] lumen speaker_engine::live_rows::runtime::tests::a_flaky_one',
  ]);
  assert.equal(
    summaryLine(output),
    'Summary [  28.001s] 2071 tests run: 2070 passed, 1 failed, 72 skipped'
  );
  assert.equal(outputTail(output, 2).at(-1), 'error: test run failed');
});

// The nextest lines below are the shapes cargo-nextest 0.9.143 printed for a throwaway crate,
// with the crate and test names replaced.
test('a retried nextest failure is named once, and a test that passed on retry is not', () => {
  const output = [
    '        PASS [   0.007s] (1/6) lumen tests::reports_FAIL_state',
    '  TRY 1 FAIL [   0.007s] (───) lumen timeline_tests::panics',
    '  TRY 1 FAIL [   0.008s] (───) lumen timeline_tests::fails_once_then_passes',
    '  TRY 1 ABRT [   0.007s] (───) lumen timeline_tests::aborts',
    '  TRY 2 FAIL [   0.006s] (───) lumen timeline_tests::panics',
    '  TRY 2 PASS [   0.005s] (2/6) lumen timeline_tests::fails_once_then_passes',
    '  TRY 2 ABRT [   0.006s] (───) lumen timeline_tests::aborts',
    '  TRY 3 FAIL [   0.006s] (3/6) lumen timeline_tests::panics',
    '  TRY 3 ABRT [   0.005s] (4/6) lumen timeline_tests::aborts',
    '  TRY 3 SLOW [>  1.000s] (───) lumen timeline_tests::sleeps',
    'TRY 3 TRMNTG [>  2.000s] (───) lumen timeline_tests::sleeps',
    '   TRY 3 TMT [   2.007s] (5/6) lumen timeline_tests::sleeps',
    'TRY 3 LKFAIL [   0.224s] (6/6) lumen timeline_tests::leaks',
    '────────────',
    '     Summary [   6.022s] 6 tests run: 2 passed (1 flaky), 3 failed (1 due to being leaky), 1 timed out, 0 skipped',
    '   FLAKY 2/3 [   0.005s] (2/6) lumen timeline_tests::fails_once_then_passes',
    '  TRY 3 FAIL [   0.006s] (3/6) lumen timeline_tests::panics',
    '  TRY 3 ABRT [   0.005s] (4/6) lumen timeline_tests::aborts',
    '   TRY 3 TMT [   2.007s] (5/6) lumen timeline_tests::sleeps',
    'TRY 3 LKFAIL [   0.224s] (6/6) lumen timeline_tests::leaks',
    'error: test run failed',
  ].join('\n');
  assert.deepEqual(failureLines(output), [
    'TRY 3 FAIL [   0.006s] (3/6) lumen timeline_tests::panics',
    'TRY 3 ABRT [   0.005s] (4/6) lumen timeline_tests::aborts',
    'TRY 3 TMT [   2.007s] (5/6) lumen timeline_tests::sleeps',
    'TRY 3 LKFAIL [   0.224s] (6/6) lumen timeline_tests::leaks',
  ]);
});

test('every way nextest reports a failed test is named, with or without a retry', () => {
  const statuses = [
    'FAIL',
    'FAIL + LEAK',
    'LEAK-FAIL',
    'TIMEOUT',
    'SIGABRT',
    'SIGKILL',
    'SIGSEGV',
    'ABORT SIG 10',
    'TRY 1 FAIL',
    'TRY 1 FL+LK',
    'TRY 1 LKFAIL',
    'TRY 1 TMT',
    'TRY 1 ABRT',
    'TRY 1 KILL',
    'TRY 1 SEGV',
    'TRY 1 SIG 10',
  ];
  for (const status of statuses) {
    const line = `${status} [   0.010s] (1/1) lumen a::b`;
    assert.deepEqual(failureLines(`   ${line}\n`), [line], status);
  }
});

test('a run cut off before its summary still names the tries that failed', () => {
  const output = '  TRY 1 FAIL [   0.007s] (───) lumen timeline_tests::panics\nKilled: 9\n';
  assert.deepEqual(failureLines(output), [
    'TRY 1 FAIL [   0.007s] (───) lumen timeline_tests::panics',
  ]);
});

test('an interrupted nextest run, with no list after its summary, still names its failures', () => {
  const output = [
    '     SIGABRT [   0.024s] (1/7) lumen tests::aborts',
    '  TRY 3 FAIL [   0.006s] (2/7) lumen timeline_tests::panics',
    '  Cancelling due to interrupt: 1 test still running',
    '      SIGINT [   0.500s] (3/7) lumen tests::sleeps',
    '────────────',
    '     Summary [   0.600s] 7 tests run: 4 passed, 3 failed, 0 skipped',
    'error: test run failed',
  ].join('\n');
  assert.deepEqual(failureLines(output), [
    'SIGABRT [   0.024s] (1/7) lumen tests::aborts',
    'TRY 3 FAIL [   0.006s] (2/7) lumen timeline_tests::panics',
    'SIGINT [   0.500s] (3/7) lumen tests::sleeps',
  ]);
});

test('passing lines that mention a failure status are not failures', () => {
  // No `Summary [` line, so every line is read, as for a vitest or node step.
  const passing = [
    '        PASS [   0.017s] (1/9) lumen tests::reports_FAIL_state',
    '  TRY 2 PASS [   0.005s] (2/9) lumen timeline_tests::fails_once_then_passes',
    '        LEAK [   0.208s] (3/9) lumen tests::leaks_but_passes',
    '        SLOW [>  1.000s] (───) lumen tests::sleeps',
    ' TERMINATING [>  2.000s] (───) lumen tests::sleeps',
    'TRY 1 TRMNTG [>  2.000s] (───) lumen timeline_tests::sleeps',
    'test tests::reports_FAIL_state ... ok',
    '   ✓ src/a.test.ts > shows a TIMEOUT [ row in red 3ms',
    'ok 12 - names a TRY 3 FAIL [ line from nextest',
  ].join('\n');
  assert.deepEqual(failureLines(passing), []);
  const flaky = [
    '     Summary [   2.006s] 9 tests run: 9 passed (1 flaky, 1 leaky), 0 skipped',
    '   FLAKY 2/3 [   0.005s] (2/9) lumen timeline_tests::fails_once_then_passes',
  ].join('\n');
  assert.deepEqual(failureLines(`${passing}\n${flaky}`), []);
});

test('failure lines, the tail and the summary show the home directory as ~', () => {
  const path = `${homedir()}/lumen-worktrees/x/src/a.rs`;
  const output = `test a::c ... FAILED\n × a > b ${path}:3:1\n${path}:3:1\n`;
  assert.deepEqual(failureLines(output), [
    'test a::c ... FAILED',
    '× a > b ~/lumen-worktrees/x/src/a.rs:3:1',
  ]);
  assert.equal(outputTail(output).at(-1), '~/lumen-worktrees/x/src/a.rs:3:1');
  assert.equal(summaryLine(output), '~/lumen-worktrees/x/src/a.rs:3:1');
  assert.equal(
    redactHome('/home/someone/a /home/someone2/b', '/home/someone'),
    '~/a /home/someone2/b'
  );
});

test('failure lines cover cargo test, vitest and node --test', () => {
  assert.deepEqual(failureLines('test a::b ... ok\ntest a::c ... FAILED\n'), [
    'test a::c ... FAILED',
  ]);
  assert.deepEqual(
    failureLines(' FAIL  src/a.test.ts > suite > breaks\n   × suite > breaks 5ms\n'),
    ['FAIL  src/a.test.ts > suite > breaks', '× suite > breaks 5ms']
  );
  assert.deepEqual(failureLines('ok 1 - fine\nnot ok 2 - broken\n'), ['not ok 2 - broken']);
  assert.deepEqual(failureLines('test result: ok. 10 passed; 0 failed\n'), []);
});

test('failure lines and the tail stay bounded', () => {
  const many = Array.from({ length: 500 }, (_, i) => `test t${i} ... FAILED`).join('\n');
  assert.equal(failureLines(many).length, 40);
  assert.equal(outputTail(many).length, 40);
  assert.ok(outputTail(`${'x'.repeat(5000)}\n`)[0].length <= 300);
});

test('a failed step records its failing tests and output tail; a passing one does not', () => {
  const failed = runCommand(
    ['node', '-e', "console.log('test a::b ... ok\\ntest a::c ... FAILED'); process.exit(101)"],
    ROOT
  );
  assert.equal(failed.exitCode, 101);
  assert.deepEqual(failed.failures, ['test a::c ... FAILED']);
  assert.equal(failed.outputTail.at(-1), 'test a::c ... FAILED');
  const passed = runCommand(['node', '-e', "console.log('test result: ok. 1 passed')"], ROOT);
  assert.equal(passed.exitCode, 0);
  assert.equal(passed.failures, undefined);
  assert.equal(passed.outputTail, undefined);
});
