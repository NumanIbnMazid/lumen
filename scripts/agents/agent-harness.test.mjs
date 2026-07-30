import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import {
  chmodSync,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const SOURCE_ROOT = resolve(fileURLToPath(new URL('../..', import.meta.url)));
const REPO_ROOT = createHarnessRepository();
const NEW_RUN = resolve(REPO_ROOT, 'scripts/agents/new-run.sh');
const WATCHDOG = resolve(REPO_ROOT, 'scripts/agents/resume-watchdog.sh');
const RUN_STATE = resolve(REPO_ROOT, 'scripts/agents/run-state.mjs');

function createHarnessRepository() {
  const root = mkdtempSync(resolve(tmpdir(), 'lumen-agent-harness-repo-'));
  const files = [
    '.agent-mode',
    'docs/project/status-board.md',
    'docs/project/tickets/operations/LUM-0183-rules-standardization-and-workflow-completion.md',
    'scripts/agents/new-run.sh',
    'scripts/agents/resume-watchdog.sh',
    'scripts/agents/run-attempt.mjs',
    'scripts/agents/run-state.mjs',
    'scripts/render-issue-body.mjs',
  ];
  for (const file of files) {
    const target = resolve(root, file);
    mkdirSync(resolve(target, '..'), { recursive: true });
    cpSync(resolve(SOURCE_ROOT, file), target);
  }
  for (const args of [
    ['init', '-b', 'feat/phase1-app-hardening'],
    ['config', 'user.name', 'Lumen Harness'],
    ['config', 'user.email', 'harness@example.invalid'],
    ['remote', 'add', 'origin', 'https://github.com/NumanIbnMazid/lumen.git'],
    ['add', '.'],
    ['commit', '-m', 'test: initialize isolated agent harness'],
  ]) {
    const result = spawnSync('git', args, { cwd: root, encoding: 'utf8' });
    assert.equal(result.status, 0, result.stderr || result.stdout);
  }
  process.once('exit', () => rmSync(root, { recursive: true, force: true }));
  return realpathSync(root);
}

function run(command, args, options = {}) {
  const watchdogEnvironment = command === WATCHDOG ? fakeProjectEnvironment() : {};
  return spawnSync(command, args, {
    cwd: REPO_ROOT,
    encoding: 'utf8',
    maxBuffer: 1024 * 1024,
    env: {
      ...process.env,
      AGENT_ATTENTION_NOTIFY: 'off',
      AGENT_PERMISSION_POLICY: 'test fixture with no repository writes',
      ...watchdogEnvironment,
      ...options.env,
    },
  });
}

function createRun(slug, goal, environment = {}) {
  const runsRoot = mkdtempSync(resolve(tmpdir(), 'lumen-agent-runs-'));
  const startedHead = run('git', ['rev-parse', 'HEAD']).stdout.trim();
  const result = run(NEW_RUN, [slug, 'LUM-0183', goal], {
    env: {
      AGENT_RUNS_ROOT: runsRoot,
      REQUIRED_VERIFICATION_JSON: '[["/usr/bin/true"]]',
      ...environment,
    },
  });
  assert.equal(result.status, 0, result.stderr || result.stdout);
  const children = readdirSync(runsRoot).filter((name) => !name.startsWith('.tmp-'));
  assert.equal(children.length, 1);
  const delivery = run('git', [
    'commit',
    '--allow-empty',
    '-m',
    `test: deliver ${slug} after run initialization`,
  ]);
  assert.equal(delivery.status, 0, delivery.stderr || delivery.stdout);
  return {
    directory: resolve(runsRoot, children[0]),
    result,
    runsRoot,
    startedHead,
  };
}

function emptyCheckpointWork(directory) {
  const path = resolve(directory, 'checkpoint.md');
  const head = run('git', ['rev-parse', '--short=12', 'HEAD']).stdout.trim();
  const checkpoint = readFileSync(path, 'utf8')
    .replace('## Done\n(nothing yet)', `## Done\n- Commit ${head}: fixture work`)
    .replace(
      /## In flight\n[\s\S]*?\n## Not started\n[\s\S]*?\n## Assumptions/,
      '## In flight\n(nothing)\n\n## Not started\n(nothing)\n\n## Assumptions'
    );
  writeFileSync(path, checkpoint);
}

function fakeProjectEnvironment(ticket = 'LUM-0183', issue = 241, status = 'In Progress') {
  const bin = mkdtempSync(resolve(tmpdir(), 'lumen-fake-gh-'));
  const gh = resolve(bin, 'gh');
  const branch = run('git', ['branch', '--show-current']).stdout.trim();
  const head = run('git', ['rev-parse', 'HEAD']).stdout.trim();
  const renderedIssue = run(process.execPath, [
    resolve(REPO_ROOT, 'scripts/render-issue-body.mjs'),
    resolve(
      REPO_ROOT,
      'docs/project/tickets/operations/LUM-0183-rules-standardization-and-workflow-completion.md'
    ),
    branch,
  ]);
  assert.equal(renderedIssue.status, 0, renderedIssue.stderr || renderedIssue.stdout);
  const body = renderedIssue.stdout.trimEnd();
  assert.notEqual(body, '');
  const graphResponse = {
    data: {
      user: {
        projectV2: {
          items: {
            nodes: [
              {
                id: 'fixture-project-item',
                isArchived: false,
                content: {
                  number: issue,
                  repository: { nameWithOwner: 'NumanIbnMazid/lumen' },
                },
                fieldValues: {
                  nodes: [
                    {
                      name: status === 'Ready' ? 'Todo' : status,
                      field: { name: 'Status' },
                    },
                    { name: status, field: { name: 'Lumen Status' } },
                    { text: ticket, field: { name: 'Ticket ID' } },
                  ],
                },
              },
            ],
            pageInfo: { hasNextPage: false, endCursor: null },
          },
        },
      },
    },
  };
  writeFileSync(
    gh,
    `#!/usr/bin/env node
const args = process.argv.slice(2);
if (args[0] === 'api') {
  process.stdout.write(${JSON.stringify(`${JSON.stringify(graphResponse)}\n`)});
} else if (args[0] === 'issue' && args[1] === 'view') {
  process.stdout.write(${JSON.stringify(`${JSON.stringify({ body, state: 'OPEN' })}\n`)});
} else if (args[0] === 'pr' && args[1] === 'view') {
  process.stdout.write(${JSON.stringify(
    `${JSON.stringify({ number: 1, headRefName: branch, headRefOid: head })}\n`
  )});
} else {
  process.stderr.write('unsupported fake gh invocation: ' + args.join(' ') + '\\n');
  process.exit(1);
}
`
  );
  chmodSync(gh, 0o755);
  return { PATH: `${bin}:${process.env.PATH}` };
}

function verifyFixture(directory, environment = {}) {
  const result = run(process.execPath, [RUN_STATE, 'verify', directory, '--', '/usr/bin/true'], {
    env: environment,
  });
  assert.equal(result.status, 0, result.stdout || result.stderr);
}

function waitForFile(path, timeoutMs = 5000) {
  return new Promise((resolvePromise, reject) => {
    const started = Date.now();
    const interval = setInterval(() => {
      if (existsSync(path)) {
        clearInterval(interval);
        resolvePromise();
      } else if (Date.now() - started > timeoutMs) {
        clearInterval(interval);
        reject(new Error(`timed out waiting for ${path}`));
      }
    }, 25);
  });
}

test('new-run safely escapes quoted goals and produces a valid contract', () => {
  const { directory, startedHead } = createRun('quoted-goal', 'Review "quoted" behavior');
  const manifest = JSON.parse(readFileSync(resolve(directory, 'manifest.json'), 'utf8'));
  assert.equal(manifest.goal, 'Review "quoted" behavior');
  assert.equal(manifest.ticket, 'LUM-0183');
  assert.equal(manifest.issue.number, 241);
  assert.equal(manifest.startedHead, startedHead);

  const validation = run(process.execPath, [RUN_STATE, 'validate', directory]);
  assert.equal(validation.status, 0, validation.stdout);
  assert.equal(JSON.parse(validation.stdout).run.complete, false);
});

test('visibility sync observations contain concrete artifact paths', () => {
  const { directory } = createRun('visibility-artifacts', 'Return usable sync evidence');
  const result = run(process.execPath, [RUN_STATE, 'sync-check', directory], {
    env: fakeProjectEnvironment(),
  });
  assert.equal(result.status, 0, result.stdout || result.stderr);
  const observation = JSON.parse(result.stdout);
  assert.deepEqual(observation.artifacts, [
    'docs/project/tickets/operations/LUM-0183-rules-standardization-and-workflow-completion.md',
    'docs/project/status-board.md',
  ]);
});

test('new-run rejects an invalid ceiling without leaving a partial run', () => {
  const runsRoot = mkdtempSync(resolve(tmpdir(), 'lumen-agent-runs-invalid-'));
  const result = run(NEW_RUN, ['invalid-ceiling', 'LUM-0183', 'Reject invalid ceiling'], {
    env: { AGENT_RUNS_ROOT: runsRoot, MAX_HOURS: '0' },
  });
  assert.equal(result.status, 1);
  assert.deepEqual(readdirSync(runsRoot), []);
});

test('completion requires an empty checkpoint and records verification evidence', () => {
  const { directory } = createRun('durable-completion', 'Record durable completion');
  const premature = run(process.execPath, [RUN_STATE, 'complete', directory, '--summary', 'Done']);
  assert.equal(premature.status, 1);
  assert.match(premature.stdout, /not-started work/);

  emptyCheckpointWork(directory);
  const checkpointPath = resolve(directory, 'checkpoint.md');
  const validCheckpoint = readFileSync(checkpointPath, 'utf8');
  writeFileSync(
    checkpointPath,
    validCheckpoint.replace(/- Commit [0-9a-f]+:/, '- Commit deadbee:')
  );
  const forgedArtifact = run(process.execPath, [
    RUN_STATE,
    'complete',
    directory,
    '--summary',
    'Must reject a forged commit',
  ]);
  assert.equal(forgedArtifact.status, 1);
  assert.match(forgedArtifact.stdout, /nonexistent commit/);
  writeFileSync(checkpointPath, validCheckpoint);

  const manifest = JSON.parse(readFileSync(resolve(directory, 'manifest.json'), 'utf8'));
  writeFileSync(
    checkpointPath,
    validCheckpoint.replace(
      /- Commit [0-9a-f]+:/,
      `- Commit ${manifest.startedHead.slice(0, 12)}: unrelated old work`
    )
  );
  const oldArtifact = run(process.execPath, [
    RUN_STATE,
    'complete',
    directory,
    '--summary',
    'Must reject work that predates this run',
  ]);
  assert.equal(oldArtifact.status, 1);
  assert.match(oldArtifact.stdout, /after this run started/);

  writeFileSync(
    checkpointPath,
    validCheckpoint.replace(/- Commit [0-9a-f]+:/, '- Branch main: unrelated branch')
  );
  const wrongBranch = run(process.execPath, [
    RUN_STATE,
    'complete',
    directory,
    '--summary',
    'Must reject an unrelated branch',
  ]);
  assert.equal(wrongBranch.status, 1);
  assert.match(wrongBranch.stdout, /must match manifest.sourceBranch/);
  writeFileSync(checkpointPath, validCheckpoint);

  const unverified = run(process.execPath, [RUN_STATE, 'complete', directory, '--summary', 'Done']);
  assert.equal(unverified.status, 1);
  assert.match(unverified.stdout, /manifest-required command/);

  verifyFixture(directory);
  const staleProject = run(
    process.execPath,
    [RUN_STATE, 'complete', directory, '--summary', 'Must reject stale Project fields'],
    { env: fakeProjectEnvironment('LUM-0183', 241, 'Todo') }
  );
  assert.equal(staleProject.status, 1);
  assert.match(staleProject.stdout, /Project fields are stale/);

  const completed = run(
    process.execPath,
    [RUN_STATE, 'complete', directory, '--summary', 'Durable completion recorded'],
    { env: fakeProjectEnvironment() }
  );
  assert.equal(completed.status, 0, completed.stdout);
  const evidence = JSON.parse(readFileSync(resolve(directory, 'completion.json'), 'utf8'));
  assert.deepEqual(evidence.verification[0].command, ['/usr/bin/true']);
  assert.equal(evidence.projectSync.issue, 241);
});

test('historical completion survives later branch and visibility evolution', () => {
  const { directory } = createRun('historical-completion', 'Preserve terminal evidence');
  emptyCheckpointWork(directory);
  verifyFixture(directory);
  const completed = run(
    process.execPath,
    [RUN_STATE, 'complete', directory, '--summary', 'Historical evidence recorded'],
    { env: fakeProjectEnvironment() }
  );
  assert.equal(completed.status, 0, completed.stdout || completed.stderr);
  const laterCommit = run('git', [
    'commit',
    '--allow-empty',
    '-m',
    'test: evolve repository after durable completion',
  ]);
  assert.equal(laterCommit.status, 0, laterCommit.stderr || laterCommit.stdout);

  const validation = run(process.execPath, [RUN_STATE, 'validate', directory]);
  assert.equal(validation.status, 0, validation.stdout || validation.stderr);
  assert.equal(JSON.parse(validation.stdout).run.complete, true);
});

test('checkpoint parser rejects duplicate, reordered, and substring headings', () => {
  for (const [slug, mutate] of [
    [
      'duplicate-heading',
      (value) => value.replace('## Resume here', '## Done\nforged\n\n## Resume here'),
    ],
    [
      'reordered-heading',
      (value) =>
        value
          .replace('## Goal', '## TEMP')
          .replace('## Done', '## Goal')
          .replace('## TEMP', '## Done'),
    ],
    ['substring-heading', (value) => value.replace('## Goal', '## Goal forged')],
  ]) {
    const { directory } = createRun(slug, 'Reject malformed checkpoint headings');
    const path = resolve(directory, 'checkpoint.md');
    writeFileSync(path, mutate(readFileSync(path, 'utf8')));
    const result = run(process.execPath, [RUN_STATE, 'validate', directory]);
    assert.equal(result.status, 1);
    assert.match(result.stdout, /each exact heading once and in order/);
  }
});

test('manifest validation re-resolves canonical issue and model routing', () => {
  const { directory } = createRun('tampered-manifest', 'Reject manifest drift');
  const path = resolve(directory, 'manifest.json');
  const original = JSON.parse(readFileSync(path, 'utf8'));
  writeFileSync(
    path,
    `${JSON.stringify({
      ...original,
      issue: { ...original.issue, number: 999 },
    })}\n`
  );
  let validation = run(process.execPath, [RUN_STATE, 'validate', directory]);
  assert.equal(validation.status, 1);
  assert.match(validation.stdout, /canonical ticket/);

  writeFileSync(
    path,
    `${JSON.stringify({
      ...original,
      modelRouting: {
        ...original.modelRouting,
        implementation: 'unbounded-frontier',
      },
    })}\n`
  );
  validation = run(process.execPath, [RUN_STATE, 'validate', directory]);
  assert.equal(validation.status, 1);
  assert.match(validation.stdout, /routing contract/);

  writeFileSync(
    path,
    `${JSON.stringify({
      ...original,
      startedHead: run('git', ['rev-parse', 'HEAD']).stdout.trim(),
    })}\n`
  );
  validation = run(process.execPath, [RUN_STATE, 'validate', directory]);
  assert.equal(validation.status, 1);
  assert.match(validation.stdout, /sealed run receipt/);
});

test('completion requires every exact verification command declared in the manifest', () => {
  const requiredCommand = ['/bin/echo', 'required-gate'];
  const { directory } = createRun('declared-verification', 'Enforce declared gates', {
    REQUIRED_VERIFICATION_JSON: JSON.stringify([requiredCommand]),
  });
  emptyCheckpointWork(directory);
  verifyFixture(directory);
  let completion = run(process.execPath, [
    RUN_STATE,
    'complete',
    directory,
    '--summary',
    'Must not accept an undeclared substitute',
  ]);
  assert.equal(completion.status, 1);
  assert.match(completion.stdout, /required verification has not run/);

  const required = run(process.execPath, [
    RUN_STATE,
    'verify',
    directory,
    '--',
    ...requiredCommand,
  ]);
  assert.equal(required.status, 0, required.stdout || required.stderr);
  completion = run(
    process.execPath,
    [RUN_STATE, 'complete', directory, '--summary', 'Declared gate passed'],
    { env: fakeProjectEnvironment() }
  );
  assert.equal(completion.status, 0, completion.stdout);
});

test('watchdog refuses to call a clean CLI exit completion without evidence', () => {
  const { directory } = createRun('clean-exit-is-not-done', 'Reject false completion');
  const result = run(WATCHDOG, [directory, '--', '/usr/bin/true'], {
    env: { WATCHDOG_POLL_SECONDS: '1' },
  });
  assert.equal(result.status, 4, result.stderr || result.stdout);
  assert.equal(existsSync(resolve(directory, 'completion.json')), false);
  assert.match(readFileSync(resolve(directory, 'ATTENTION.md'), 'utf8'), /Exit code 0 proves only/);
});

test('watchdog rejects an empty directory instead of inventing a run', () => {
  const directory = mkdtempSync(resolve(tmpdir(), 'lumen-empty-run-'));
  const result = run(WATCHDOG, [directory, '--', '/usr/bin/true']);
  assert.equal(result.status, 4, result.stderr || result.stdout);
  assert.match(result.stderr, /manifest\.json is missing or invalid/);
  assert.doesNotMatch(result.stderr, /run complete/);
});

test('corrupt post-attempt state still produces durable emergency attention', () => {
  const { directory } = createRun('corrupt-after-attempt', 'Escalate damaged run state');
  const fixtureRoot = mkdtempSync(resolve(tmpdir(), 'lumen-corrupt-agent-'));
  const fakeAgent = resolve(fixtureRoot, 'corrupt.sh');
  writeFileSync(
    fakeAgent,
    `#!/usr/bin/env bash
sed 's/## Resume here/## Resume missing/' "$TEST_RUN_DIRECTORY/checkpoint.md" >"$TEST_RUN_DIRECTORY/checkpoint.tmp"
mv "$TEST_RUN_DIRECTORY/checkpoint.tmp" "$TEST_RUN_DIRECTORY/checkpoint.md"
exit 1
`
  );
  chmodSync(fakeAgent, 0o755);
  const result = run(WATCHDOG, [directory, '--', fakeAgent], {
    env: { TEST_RUN_DIRECTORY: directory },
  });
  assert.equal(result.status, 4, result.stderr || result.stdout);
  assert.match(readFileSync(resolve(directory, 'ATTENTION.md'), 'utf8'), /corrupted unattended/);
  const pending = JSON.parse(readFileSync(resolve(directory, 'status-sync-pending.json'), 'utf8'));
  assert.equal(pending.contractInvalid, true);
});

test('watchdog requires an explicit agent command and permission policy', () => {
  const { directory } = createRun('explicit-agent-command', 'Require explicit launch policy');
  let result = run(WATCHDOG, [directory]);
  assert.equal(result.status, 4);
  assert.match(result.stderr, /explicit agent command/);
  assert.equal(existsSync(resolve(directory, '.watchdog.lock')), false);

  result = run(WATCHDOG, [directory, '--', '/usr/bin/true'], {
    env: { AGENT_PERMISSION_POLICY: '' },
  });
  assert.equal(result.status, 4);
  assert.match(result.stderr, /must describe the owner-approved/);

  result = run(WATCHDOG, [directory, '--', '/usr/bin/true', '--dangerously-skip-permissions'], {
    env: { AGENT_PERMISSION_POLICY: 'owner-approved policy' },
  });
  assert.equal(result.status, 4);
  assert.match(result.stderr, /permission bypass is forbidden/);

  result = run(
    WATCHDOG,
    [directory, '--', '/usr/bin/true', '--permission-mode', 'bypassPermissions'],
    { env: { AGENT_PERMISSION_POLICY: 'owner-approved policy' } }
  );
  assert.equal(result.status, 4);
  assert.match(result.stderr, /permission bypass is forbidden/);

  result = run(WATCHDOG, [directory, '--', '/bin/sh', '-c', 'claude -p'], {
    env: { AGENT_PERMISSION_POLICY: 'owner-approved policy' },
  });
  assert.equal(result.status, 4);
  assert.match(result.stderr, /shell and env wrappers are forbidden/);

  result = run(WATCHDOG, [directory, '--', '/bin/bash', '-lc', 'claude -p'], {
    env: { AGENT_PERMISSION_POLICY: 'owner-approved policy' },
  });
  assert.equal(result.status, 4);
  assert.match(result.stderr, /shell and env wrappers are forbidden/);

  result = run(WATCHDOG, [directory, '--', '/usr/bin/env', 'bash', '-c', 'claude -p'], {
    env: { AGENT_PERMISSION_POLICY: 'owner-approved policy' },
  });
  assert.equal(result.status, 4);
  assert.match(result.stderr, /shell and env wrappers are forbidden/);

  result = run(
    WATCHDOG,
    [
      directory,
      '--',
      '/usr/bin/true',
      '--sandbox',
      'danger-full-access',
      '--ask-for-approval',
      'never',
    ],
    { env: { AGENT_PERMISSION_POLICY: 'owner-approved policy' } }
  );
  assert.equal(result.status, 4);
  assert.match(result.stderr, /permission bypass is forbidden/);
});

test('watchdog refuses to launch when remote visibility records are stale', () => {
  const { directory } = createRun('stale-launch-sync', 'Require live visibility sync');
  const fixtureRoot = mkdtempSync(resolve(tmpdir(), 'lumen-stale-sync-agent-'));
  const marker = resolve(fixtureRoot, 'launched');
  const fakeAgent = resolve(fixtureRoot, 'must-not-run.sh');
  writeFileSync(fakeAgent, `#!/usr/bin/env bash\nprintf launched >"$TEST_LAUNCH_MARKER"\n`);
  chmodSync(fakeAgent, 0o755);

  const result = run(WATCHDOG, [directory, '--', fakeAgent], {
    env: {
      ...fakeProjectEnvironment('LUM-0183', 241, 'Todo'),
      TEST_LAUNCH_MARKER: marker,
    },
  });
  assert.equal(result.status, 4, result.stderr || result.stdout);
  assert.match(result.stderr, /Project fields are stale/);
  assert.equal(existsSync(marker), false);
  assert.equal(existsSync(resolve(directory, 'attempts')), false);
});

test('watchdog accepts a validated completion marker', () => {
  const { directory } = createRun('validated-watchdog-done', 'Accept real completion');
  const fixtureRoot = mkdtempSync(resolve(tmpdir(), 'lumen-fake-agent-'));
  const fakeAgent = resolve(fixtureRoot, 'complete-run.mjs');
  writeFileSync(
    fakeAgent,
    `import { readFileSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { resolve } from 'node:path';
const directory = process.env.TEST_RUN_DIRECTORY;
const checkpointPath = resolve(directory, 'checkpoint.md');
const checkpoint = readFileSync(checkpointPath, 'utf8')
  .replace(
    '## Done\\n(nothing yet)',
    '## Done\\n- Commit ${run('git', [
      'rev-parse',
      '--short=12',
      'HEAD',
    ]).stdout.trim()}: fake bounded fixture',
  )
  .replace(
    /## In flight\\n[\\s\\S]*?\\n## Not started\\n[\\s\\S]*?\\n## Assumptions/,
    '## In flight\\n(nothing)\\n\\n## Not started\\n(nothing)\\n\\n## Assumptions',
  );
writeFileSync(checkpointPath, checkpoint);
let result = spawnSync(process.execPath, [
  process.env.TEST_RUN_STATE,
  'verify',
  directory,
  '--',
  '/usr/bin/true',
], { encoding: 'utf8', env: process.env });
if (result.status !== 0) {
  process.stdout.write(result.stdout);
  process.stderr.write(result.stderr);
  process.exit(result.status ?? 1);
}
result = spawnSync(process.execPath, [
  process.env.TEST_RUN_STATE,
  'complete',
  directory,
  '--summary',
  'Fake agent completed its bounded fixture',
], { encoding: 'utf8', env: process.env });
process.stdout.write(result.stdout);
process.stderr.write(result.stderr);
process.exit(result.status ?? 1);
`
  );
  const result = run(WATCHDOG, [directory, '--', process.execPath, fakeAgent], {
    env: {
      ...fakeProjectEnvironment(),
      TEST_RUN_DIRECTORY: directory,
      TEST_RUN_STATE: RUN_STATE,
    },
  });
  assert.equal(result.status, 0, result.stderr || result.stdout);
  assert.equal(
    JSON.parse(readFileSync(resolve(directory, 'completion.json'), 'utf8')).runId.includes(
      'validated-watchdog-done'
    ),
    true
  );
});

test('watchdog short-circuits an already completed run without launching a command', () => {
  const { directory } = createRun('precompleted-run', 'Do not relaunch completed work');
  emptyCheckpointWork(directory);
  verifyFixture(directory);
  const projectEnvironment = fakeProjectEnvironment();
  const completed = run(
    process.execPath,
    [RUN_STATE, 'complete', directory, '--summary', 'Already complete'],
    { env: projectEnvironment }
  );
  assert.equal(completed.status, 0, completed.stdout);

  const fixtureRoot = mkdtempSync(resolve(tmpdir(), 'lumen-never-agent-'));
  const marker = resolve(fixtureRoot, 'launched');
  const fakeAgent = resolve(fixtureRoot, 'must-not-run.sh');
  writeFileSync(fakeAgent, `#!/usr/bin/env bash\nprintf launched >"$TEST_LAUNCH_MARKER"\n`);
  chmodSync(fakeAgent, 0o755);
  const watchdog = run(WATCHDOG, [directory, '--', fakeAgent], {
    env: { ...projectEnvironment, TEST_LAUNCH_MARKER: marker },
  });
  assert.equal(watchdog.status, 0, watchdog.stderr || watchdog.stdout);
  assert.equal(existsSync(marker), false);
});

test('watchdog rejects a structurally plausible but forged completion marker', () => {
  const { directory } = createRun('forged-completion', 'Reject forged durable evidence');
  emptyCheckpointWork(directory);
  const manifest = JSON.parse(readFileSync(resolve(directory, 'manifest.json'), 'utf8'));
  writeFileSync(
    resolve(directory, 'completion.json'),
    `${JSON.stringify({
      schemaVersion: 1,
      runId: manifest.runId,
      completedAt: new Date().toISOString(),
      summary: 'Forged',
      verification: [
        {
          command: ['/usr/bin/true'],
          exitCode: 0,
          finishedAt: new Date().toISOString(),
          log: '/tmp/nonexistent-verification.log',
        },
      ],
      deliveryArtifacts: [{ type: 'commit', value: 'deadbee' }],
      projectSync: {
        ticket: 'LUM-0183',
        issue: 241,
        status: 'In Progress',
        checkedAt: new Date().toISOString(),
      },
    })}\n`
  );
  const result = run(WATCHDOG, [directory, '--', '/usr/bin/true']);
  assert.equal(result.status, 4, result.stderr || result.stdout);
  assert.match(result.stderr, /completion contract|verification/);
});

test('watchdog stops its own child at the manifest wall-clock ceiling', () => {
  const { directory } = createRun('wall-clock-ceiling', 'Enforce the hard duration ceiling', {
    MAX_HOURS: '0.001',
  });
  const fixtureRoot = mkdtempSync(resolve(tmpdir(), 'lumen-fake-agent-'));
  const fakeAgent = resolve(fixtureRoot, 'slow-agent.sh');
  writeFileSync(fakeAgent, '#!/usr/bin/env bash\nsleep 5\n');
  chmodSync(fakeAgent, 0o755);

  const result = run(WATCHDOG, [directory, '--', fakeAgent], {
    env: {},
  });
  assert.equal(result.status, 2, result.stderr || result.stdout);
  assert.match(result.stderr, /wall-clock ceiling/);
  assert.match(readFileSync(resolve(directory, 'ATTENTION.md'), 'utf8'), /hard duration ceiling/);
});

test('wall-clock timeout terminates the complete owned process group', () => {
  const { directory } = createRun('process-group-ceiling', 'Stop descendant workers', {
    MAX_HOURS: '0.001',
  });
  const fixtureRoot = mkdtempSync(resolve(tmpdir(), 'lumen-process-tree-'));
  const fakeAgent = resolve(fixtureRoot, 'parent.sh');
  const descendantPid = resolve(fixtureRoot, 'descendant.pid');
  writeFileSync(
    fakeAgent,
    `#!/usr/bin/env bash
bash -c 'trap "" TERM; printf "%s\\n" "$$" >"$TEST_DESCENDANT_PID"; while :; do sleep 1; done' &
while :; do sleep 1; done
`
  );
  chmodSync(fakeAgent, 0o755);
  const result = run(WATCHDOG, [directory, '--', fakeAgent], {
    env: { TEST_DESCENDANT_PID: descendantPid },
  });
  assert.equal(result.status, 2, result.stderr || result.stdout);
  const pid = Number(readFileSync(descendantPid, 'utf8').trim());
  assert.throws(() => process.kill(pid, 0), /ESRCH/);
});

test('an agent exit code 124 is not mistaken for the supervisor timeout', () => {
  const { directory } = createRun('literal-exit-124', 'Distinguish child status from timeout');
  const fixtureRoot = mkdtempSync(resolve(tmpdir(), 'lumen-exit-124-'));
  const fakeAgent = resolve(fixtureRoot, 'exit-124.sh');
  writeFileSync(fakeAgent, '#!/usr/bin/env bash\nexit 124\n');
  chmodSync(fakeAgent, 0o755);
  const result = run(WATCHDOG, [directory, '--', fakeAgent]);
  assert.equal(result.status, 3, result.stderr || result.stdout);
  assert.doesNotMatch(result.stderr, /wall-clock ceiling/);
  assert.match(readFileSync(resolve(directory, 'ATTENTION.md'), 'utf8'), /outside a usage-limit/);
});

test('watchdog classifies each attempt from its own output', () => {
  const { directory } = createRun('attempt-isolation', 'Keep attempt logs isolated');
  const fixtureRoot = mkdtempSync(resolve(tmpdir(), 'lumen-fake-agent-'));
  const fakeAgent = resolve(fixtureRoot, 'fail-in-sequence.sh');
  const counter = resolve(fixtureRoot, 'counter');
  writeFileSync(
    fakeAgent,
    `#!/usr/bin/env bash
set -u
counter="$TEST_COUNTER"
value=0
if [ -f "$counter" ]; then value="$(sed -n '1p' "$counter")"; fi
value=$((value + 1))
printf '%s\\n' "$value" >"$counter"
if [ "$value" -eq 1 ]; then
  echo "usage limit reached; resets in 0 minutes" >&2
fi
exit 1
`
  );
  chmodSync(fakeAgent, 0o755);
  const result = run(WATCHDOG, [directory, '--', fakeAgent], {
    env: {
      DEFAULT_BACKOFF: '0',
      RESET_JITTER_MAX: '0',
      RESET_MARGIN: '0',
      TEST_COUNTER: counter,
    },
  });
  assert.equal(result.status, 3, result.stderr || result.stdout);
  assert.equal(readFileSync(counter, 'utf8').trim(), '3');
  const attempts = readdirSync(resolve(directory, 'attempts')).filter((name) =>
    /^attempt-\d{4}\.log$/.test(name)
  );
  assert.deepEqual(attempts, ['attempt-0001.log', 'attempt-0002.log', 'attempt-0003.log']);
  assert.doesNotMatch(
    readFileSync(resolve(directory, 'attempts/attempt-0002.log'), 'utf8'),
    /usage limit/
  );
});

test('watchdog transports the prompt on stdin instead of process arguments', () => {
  const { directory } = createRun('stdin-prompt', 'Keep the durable brief out of argv');
  const fixtureRoot = mkdtempSync(resolve(tmpdir(), 'lumen-stdin-prompt-'));
  const fakeAgent = resolve(fixtureRoot, 'inspect-prompt.sh');
  const capture = resolve(fixtureRoot, 'capture');
  writeFileSync(
    fakeAgent,
    `#!/usr/bin/env bash
set -u
printf 'argc=%s\\n' "$#" >>"$TEST_PROMPT_CAPTURE"
cat >>"$TEST_PROMPT_CAPTURE"
printf '\\n' >>"$TEST_PROMPT_CAPTURE"
exit 1
`
  );
  chmodSync(fakeAgent, 0o755);
  const result = run(WATCHDOG, [directory, '--', fakeAgent], {
    env: { TEST_PROMPT_CAPTURE: capture },
  });
  assert.equal(result.status, 3, result.stderr || result.stdout);
  const received = readFileSync(capture, 'utf8');
  assert.match(received, /^argc=0$/m);
  assert.match(received, /GOAL: Keep the durable brief out of argv/);
  assert.equal(
    readdirSync(resolve(directory, 'attempts')).some((name) => name.endsWith('.prompt')),
    false
  );
});

test('watchdog launches the agent from the repository root', () => {
  const { directory } = createRun('repository-cwd', 'Use the canonical repository root');
  const fixtureRoot = mkdtempSync(resolve(tmpdir(), 'lumen-repository-cwd-'));
  const fakeAgent = resolve(fixtureRoot, 'capture-cwd.sh');
  const capture = resolve(fixtureRoot, 'capture');
  writeFileSync(fakeAgent, '#!/usr/bin/env bash\npwd >"$TEST_CWD_CAPTURE"\nexit 1\n');
  chmodSync(fakeAgent, 0o755);
  const result = spawnSync(WATCHDOG, [directory, '--', fakeAgent], {
    cwd: fixtureRoot,
    encoding: 'utf8',
    env: {
      ...process.env,
      AGENT_ATTENTION_NOTIFY: 'off',
      AGENT_PERMISSION_POLICY: 'test fixture with no repository writes',
      ...fakeProjectEnvironment(),
      TEST_CWD_CAPTURE: capture,
    },
  });
  assert.equal(result.status, 3, result.stderr || result.stdout);
  assert.equal(realpathSync(readFileSync(capture, 'utf8').trim()), REPO_ROOT);
});

test('provider-limit classification ignores model text on stdout', () => {
  const { directory } = createRun('stderr-limit-only', 'Classify provider errors safely');
  const fixtureRoot = mkdtempSync(resolve(tmpdir(), 'lumen-stdout-limit-'));
  const fakeAgent = resolve(fixtureRoot, 'stdout-limit.sh');
  const counter = resolve(fixtureRoot, 'counter');
  writeFileSync(
    fakeAgent,
    `#!/usr/bin/env bash
value=0
if [ -f "$TEST_COUNTER" ]; then value="$(sed -n '1p' "$TEST_COUNTER")"; fi
value=$((value + 1))
printf '%s\\n' "$value" >"$TEST_COUNTER"
echo "The model discussed HTTP 429 and rate limit handling."
exit 1
`
  );
  chmodSync(fakeAgent, 0o755);
  const result = run(WATCHDOG, [directory, '--', fakeAgent], {
    env: { TEST_COUNTER: counter },
  });
  assert.equal(result.status, 3, result.stderr || result.stdout);
  assert.equal(readFileSync(counter, 'utf8').trim(), '2');
});

test('watchdog rechecks remaining wall budget after a limited attempt', () => {
  const { directory } = createRun('stale-wall-budget', 'Do not reuse stale remaining time', {
    MAX_HOURS: '0.0015',
  });
  const fixtureRoot = mkdtempSync(resolve(tmpdir(), 'lumen-stale-budget-'));
  const fakeAgent = resolve(fixtureRoot, 'slow-limit.sh');
  const counter = resolve(fixtureRoot, 'counter');
  writeFileSync(
    fakeAgent,
    `#!/usr/bin/env bash
value=0
if [ -f "$TEST_COUNTER" ]; then value="$(sed -n '1p' "$TEST_COUNTER")"; fi
value=$((value + 1))
printf '%s\\n' "$value" >"$TEST_COUNTER"
sleep 4
echo "usage limit reached; resets in 0 minutes" >&2
exit 1
`
  );
  chmodSync(fakeAgent, 0o755);
  const result = run(WATCHDOG, [directory, '--', fakeAgent], {
    env: {
      DEFAULT_BACKOFF: '2',
      RESET_JITTER_MAX: '0',
      RESET_MARGIN: '0',
      TEST_COUNTER: counter,
    },
  });
  assert.equal(result.status, 2, result.stderr || result.stdout);
  assert.equal(readFileSync(counter, 'utf8').trim(), '1');
  assert.match(result.stderr, /wall-clock ceiling|budget/);
});

test('watchdog re-runs the full launch gate before a provider-limit resume', () => {
  const { directory } = createRun('status-drift', 'Stop when ownership status changes');
  const fixtureRoot = mkdtempSync(resolve(tmpdir(), 'lumen-status-drift-'));
  const fakeAgent = resolve(fixtureRoot, 'drift-status.sh');
  const counter = resolve(fixtureRoot, 'counter');
  const ticket = resolve(
    REPO_ROOT,
    'docs/project/tickets/operations/LUM-0183-rules-standardization-and-workflow-completion.md'
  );
  const originalTicket = readFileSync(ticket, 'utf8');
  writeFileSync(
    fakeAgent,
    `#!/usr/bin/env bash
set -u
value=0
if [ -f "$TEST_COUNTER" ]; then value="$(sed -n '1p' "$TEST_COUNTER")"; fi
value=$((value + 1))
printf '%s\\n' "$value" >"$TEST_COUNTER"
sed -i.bak 's/^\\*\\*Status:\\*\\* In Progress$/\\*\\*Status:\\*\\* Deferred/' "$TEST_TICKET"
echo "usage limit reached; resets in 0 minutes" >&2
exit 1
`
  );
  chmodSync(fakeAgent, 0o755);
  try {
    const result = run(WATCHDOG, [directory, '--', fakeAgent], {
      env: {
        DEFAULT_BACKOFF: '0',
        RESET_JITTER_MAX: '0',
        RESET_MARGIN: '0',
        TEST_COUNTER: counter,
        TEST_TICKET: ticket,
      },
    });
    assert.equal(result.status, 4, result.stderr || result.stdout);
    assert.equal(readFileSync(counter, 'utf8').trim(), '1');
    assert.match(result.stderr, /requires ticket status In Progress/);
  } finally {
    writeFileSync(ticket, originalTicket);
    rmSync(`${ticket}.bak`, { force: true });
  }
});

test('80 percent budget wind-down prevents another watchdog launch', () => {
  const { directory } = createRun('budget-wind-down', 'Stop before overspend', {
    MAX_COST_USD: '0.0125',
  });
  writeFileSync(
    resolve(directory, 'budget.jsonl'),
    `${JSON.stringify({
      timestamp: new Date().toISOString(),
      unit: 'unit-1',
      model: 'test',
      approxTokens: 10,
      costUsd: 0.01,
    })}\n`
  );
  const budget = run(process.execPath, [RUN_STATE, 'budget', directory]);
  assert.equal(budget.status, 10, budget.stdout);

  const watchdog = run(WATCHDOG, [directory, '--', '/usr/bin/true']);
  assert.equal(watchdog.status, 2, watchdog.stderr || watchdog.stdout);
  assert.equal(readdirSync(resolve(directory, 'attempts')).length, 0);
  assert.match(readFileSync(resolve(directory, 'ATTENTION.md'), 'utf8'), /80% wind-down/);
  assert.equal(existsSync(resolve(directory, 'status-sync-pending.json')), true);
});

test('only one watchdog can own and launch a run', async () => {
  const { directory } = createRun('exclusive-watchdog', 'Enforce exclusive ownership');
  const fixtureRoot = mkdtempSync(resolve(tmpdir(), 'lumen-exclusive-watchdog-'));
  const fakeAgent = resolve(fixtureRoot, 'blocking-agent.sh');
  const started = resolve(fixtureRoot, 'started');
  writeFileSync(
    fakeAgent,
    `#!/usr/bin/env bash
if [ -f "$TEST_STARTED" ]; then
  value="$(sed -n '1p' "$TEST_STARTED")"
else
  value=0
fi
value=$((value + 1))
printf '%s\\n' "$value" >"$TEST_STARTED"
sleep 60
`
  );
  chmodSync(fakeAgent, 0o755);
  const environment = {
    ...process.env,
    AGENT_ATTENTION_NOTIFY: 'off',
    AGENT_PERMISSION_POLICY: 'test fixture with no repository writes',
    ...fakeProjectEnvironment(),
    TEST_STARTED: started,
  };
  const first = spawn(WATCHDOG, [directory, '--', fakeAgent], {
    cwd: REPO_ROOT,
    env: environment,
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  await waitForFile(started);

  const second = run(WATCHDOG, [directory, '--', fakeAgent], {
    env: { TEST_STARTED: started },
  });
  assert.equal(second.status, 4, second.stderr || second.stdout);
  assert.match(second.stderr, /already active/);

  first.kill('SIGTERM');
  await new Promise((resolvePromise) => first.once('close', resolvePromise));
  assert.equal(readFileSync(started, 'utf8').trim(), '1');
});

test('public attention requires explicit notification and rejects private-looking data', () => {
  const { directory } = createRun('scrubbed-attention', 'Keep issue comments scrubbed');
  const result = run(process.execPath, [
    RUN_STATE,
    'attention',
    directory,
    '--level',
    'A1',
    '--question',
    'Can this publish?',
    '--why',
    'A local file at /Users/private/meeting.wav was involved.',
    '--recommendation',
    'Review locally.',
    '--alternatives',
    'Keep parked.',
    '--needed',
    'A decision.',
    '--parked',
    'This run.',
    '--continuing',
    'Nothing.',
    '--notify',
    'issue',
    '--scrubbed',
    'yes',
  ]);
  assert.equal(result.status, 1);
  assert.match(result.stdout, /unsafe for a public issue/);
  assert.equal(existsSync(resolve(directory, 'ATTENTION.md')), false);
});

test('owner attention cannot resolve before Blocked sync and an explicit decision', () => {
  const { directory } = createRun('attention-decision-gate', 'Keep owner questions open');
  const attention = run(process.execPath, [
    RUN_STATE,
    'attention',
    directory,
    '--level',
    'A1',
    '--question',
    'Should this resume?',
    '--why',
    'An owner decision is required.',
    '--recommendation',
    'Review the checkpoint.',
    '--alternatives',
    'Resume or defer.',
    '--needed',
    'Choose a path.',
    '--parked',
    'This run.',
    '--continuing',
    'Nothing.',
    '--ticket-blocked',
    'yes',
  ]);
  assert.equal(attention.status, 0, attention.stdout);

  const resolveEarly = run(process.execPath, [
    RUN_STATE,
    'resolve-attention',
    directory,
    '--owner-approved',
    'yes',
    '--decision',
    'Resume',
  ]);
  assert.equal(resolveEarly.status, 1);
  assert.match(resolveEarly.stdout, /reconcile-attention/);
  assert.equal(existsSync(resolve(directory, 'ATTENTION.md')), true);
  assert.equal(existsSync(resolve(directory, 'status-sync-pending.json')), true);
});

test('verification evidence is invalidated by later repository changes', () => {
  const { directory } = createRun('stale-verification', 'Reject stale check evidence');
  emptyCheckpointWork(directory);
  verifyFixture(directory);
  const marker = resolve(REPO_ROOT, '.agent-harness-fingerprint-marker');
  writeFileSync(marker, 'changed after verification\n');
  try {
    const result = run(
      process.execPath,
      [RUN_STATE, 'complete', directory, '--summary', 'Must not complete'],
      { env: fakeProjectEnvironment() }
    );
    assert.equal(result.status, 1);
    assert.match(result.stdout, /changed after required verification/);
  } finally {
    rmSync(marker, { force: true });
  }
});
