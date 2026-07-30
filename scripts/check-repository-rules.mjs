#!/usr/bin/env node

import { spawnSync } from 'node:child_process';
import { constants, accessSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));

const REQUIRED = [
  ['.rules/README.md', ['canonical source', '.rules/PROCESS.md']],
  [
    '.rules/PROCESS.md',
    [
      'Status',
      'Lumen Status',
      'Capability discovery and selection',
      'read the Project item back',
      'both active and archived items',
      'Write for the owner, not for the system',
      'plain, natural English',
      'owner-gated choice',
    ],
  ],
  ['.rules/git-and-authorship.mdc', ['alwaysApply: true', 'Never add AI/tool signatures']],
  ['.rules/shipping-and-tests.mdc', ['alwaysApply: true', 'git status --short --branch']],
  ['.rules/lumen-theming.mdc', ['alwaysApply: true', 'daybreak']],
  ['.rules/security-and-privacy.mdc', ['alwaysApply: true', 'Never commit secrets', 'fail closed']],
  ['.rules/prompt-refinement.mdc', ['alwaysApply: true', 'Structured prompt form', 'ASSUMPTIONS']],
  [
    '.rules/blocked-verification.mdc',
    ['alwaysApply: true', 'The provider is not the gate', 'Never acceptable'],
  ],
  ['.agent-mode', ['mode:', 'watchdog:']],
  // LUM-0185: every tool entrypoint must route to blocked-verification, not only
  // `.rules/README.md`. It is the rule that decides whether a merge is legitimate when hosted
  // CI cannot run, and an entrypoint that omits it sends that tool into a false deadlock.
  [
    'AGENTS.md',
    ['.rules/prompt-refinement.mdc', 'AGENTIC-WORKFLOW.md', '.rules/blocked-verification.mdc'],
  ],
  ['CLAUDE.md', ['.rules/README.md', 'AGENTIC-WORKFLOW.md', '.rules/blocked-verification.mdc']],
  [
    '.cursor/rules/repository-rules.mdc',
    [
      'alwaysApply: true',
      'for the whole session when mode is',
      'AGENTIC-WORKFLOW.md',
      '.rules/blocked-verification.mdc',
    ],
  ],
  [
    'scripts/agents/session-context.sh',
    [
      'LUMEN SESSION GOVERNANCE',
      'AGENTIC-WORKFLOW.md',
      'Ticket-first',
      '--json',
      '.rules/blocked-verification.mdc',
    ],
  ],
  [
    'scripts/agents/run-state.mjs',
    [
      'schemaVersion',
      'completion.json',
      'verification.jsonl',
      'requiredVerification',
      'startedHead',
      'sealed run receipt',
      'status-sync-pending.json',
      'reconcile-attention',
      'sync-check',
      'PROJECT_ITEMS_QUERY',
      'ATTENTION.md',
    ],
  ],
  ['scripts/agents/run-attempt.mjs', ['detached: true', 'process.kill(-child.pid', 'SIGKILL']],
  ['scripts/agents/new-run.sh', ['run-state.mjs', 'AGENT_RUNS_ROOT', '<ticket-id> <goal...>']],
  [
    'scripts/agents/resume-watchdog.sh',
    [
      '.watchdog.lock',
      'completion.json',
      'ATTEMPT_STDERR',
      'budget_before_launch',
      'AGENT_PERMISSION_POLICY',
      'danger-full-access',
    ],
  ],
  [
    '.claude/settings.json',
    ['SessionStart', '$CLAUDE_PROJECT_DIR/scripts/agents/session-context.sh'],
  ],
  [
    '.gemini/settings.json',
    [
      'context',
      'fileName',
      'SessionStart',
      '$GEMINI_PROJECT_DIR/scripts/agents/session-context.sh',
    ],
  ],
  [
    'AGENTIC-WORKFLOW.md',
    [
      '.agent-mode',
      'Prompt Refinement Protocol',
      'completion.json',
      'operational evidence',
      '.rules/blocked-verification.mdc',
    ],
  ],
  [
    'package.json',
    [
      '"agents:check"',
      'scripts/agents/agent-harness.test.mjs',
      '"ci:parity"',
      'scripts/ci-parity.mjs',
    ],
  ],
  [
    '.gitignore',
    ['Retired loopdriver safety backstop', '.loopdriver/', 'never use this as current tooling'],
  ],
  ['docs/project/PROCESS.md', ['../../.rules/PROCESS.md', 'compatibility entrypoint']],
  [
    'docs/project/templates/ticket-template.md',
    ['Owner review / decision', 'plain-language progress note'],
  ],
  ['scripts/render-issue-body.mjs', ['Why this matters', 'Owner review / decision']],
];

export function checkRepositoryRules(root = ROOT) {
  const failures = [];

  for (const [path, requiredFragments] of REQUIRED) {
    let text;
    try {
      text = readFileSync(resolve(root, path), 'utf8');
    } catch (error) {
      failures.push(`${path}: missing or unreadable (${error.code ?? error.message})`);
      continue;
    }

    for (const fragment of requiredFragments) {
      if (!text.includes(fragment)) {
        failures.push(`${path}: missing required marker ${JSON.stringify(fragment)}`);
      }
    }
  }

  let modeText = '';
  try {
    modeText = readFileSync(resolve(root, '.agent-mode'), 'utf8');
  } catch {
    // The required-file loop already reports this.
  }
  const modes = [...modeText.matchAll(/^mode:\s*(\S+)\s*$/gm)].map((match) => match[1]);
  const watchdogs = [...modeText.matchAll(/^watchdog:\s*(\S+)\s*$/gm)].map((match) => match[1]);
  if (modes.length !== 1 || !['agentic', 'regular'].includes(modes[0])) {
    failures.push('.agent-mode: requires exactly one valid mode (agentic|regular)');
  }
  if (watchdogs.length !== 1 || !['on', 'off'].includes(watchdogs[0])) {
    failures.push('.agent-mode: requires exactly one valid watchdog value (on|off)');
  }

  let claudeSettings;
  let geminiSettings;
  try {
    claudeSettings = JSON.parse(readFileSync(resolve(root, '.claude/settings.json'), 'utf8'));
  } catch (error) {
    failures.push(`.claude/settings.json: invalid JSON (${error.message})`);
  }
  try {
    geminiSettings = JSON.parse(readFileSync(resolve(root, '.gemini/settings.json'), 'utf8'));
  } catch (error) {
    failures.push(`.gemini/settings.json: invalid JSON (${error.message})`);
  }
  const claudeCommand = claudeSettings?.hooks?.SessionStart?.[0]?.hooks?.[0]?.command;
  if (!claudeCommand?.includes('$CLAUDE_PROJECT_DIR/scripts/agents/session-context.sh')) {
    failures.push('.claude/settings.json: SessionStart hook must use CLAUDE_PROJECT_DIR');
  }
  if (Object.hasOwn(geminiSettings ?? {}, 'contextFileName')) {
    failures.push('.gemini/settings.json: obsolete top-level contextFileName is forbidden');
  }
  const geminiContext = geminiSettings?.context?.fileName;
  if (!Array.isArray(geminiContext) || !geminiContext.includes('AGENTS.md')) {
    failures.push('.gemini/settings.json: context.fileName must include AGENTS.md');
  }
  const geminiCommand = geminiSettings?.hooks?.SessionStart?.[0]?.hooks?.[0]?.command;
  if (
    !geminiCommand?.includes('$GEMINI_PROJECT_DIR/scripts/agents/session-context.sh') ||
    !geminiCommand.includes('--json')
  ) {
    failures.push('.gemini/settings.json: SessionStart hook must inject structured governance');
  }

  for (const script of [
    'scripts/agents/new-run.sh',
    'scripts/agents/resume-watchdog.sh',
    'scripts/agents/session-context.sh',
  ]) {
    try {
      accessSync(resolve(root, script), constants.X_OK);
    } catch {
      failures.push(`${script}: must be executable`);
    }
    const syntax = spawnSync('bash', ['-n', resolve(root, script)], { encoding: 'utf8' });
    if (syntax.status !== 0) {
      failures.push(`${script}: bash syntax failed (${syntax.stderr.trim()})`);
    }
  }
  const stateSyntax = spawnSync(process.execPath, [
    '--check',
    resolve(root, 'scripts/agents/run-state.mjs'),
  ]);
  if (stateSyntax.status !== 0) {
    failures.push('scripts/agents/run-state.mjs: node syntax check failed');
  }
  const attemptSyntax = spawnSync(process.execPath, [
    '--check',
    resolve(root, 'scripts/agents/run-attempt.mjs'),
  ]);
  if (attemptSyntax.status !== 0) {
    failures.push('scripts/agents/run-attempt.mjs: node syntax check failed');
  }
  try {
    accessSync(resolve(root, 'scripts/agents/run-attempt.mjs'), constants.X_OK);
  } catch {
    failures.push('scripts/agents/run-attempt.mjs: must be executable');
  }
  for (const liveFile of [
    'scripts/speaker-harness.sh',
    'scripts/der-nspeaker-benchmark.sh',
    'scripts/der-real-benchmark.sh',
    'scripts/der-shortturn-benchmark.sh',
    'docs/project/tickets/desktop-quality/LUM-0119-real-audio-speaker-harness-runnability.md',
  ]) {
    try {
      const liveText = readFileSync(resolve(root, liveFile), 'utf8');
      if (liveText.includes('.loopdriver/')) {
        failures.push(`${liveFile}: live loopdriver path must stay retired`);
      }
      if (liveText.includes('.lumen/eval-cache')) {
        failures.push(`${liveFile}: evaluation audio must use the XDG cache`);
      }
    } catch {
      // Other repository checks own these files; do not duplicate missing-file noise here.
    }
  }

  return failures;
}

function main() {
  const failures = checkRepositoryRules();
  if (failures.length > 0) {
    console.error('Repository rule check failed:');
    for (const failure of failures) console.error(`- ${failure}`);
    process.exitCode = 1;
    return;
  }

  console.log(`OK — ${REQUIRED.length} repository rule entrypoints are discoverable and complete.`);
}

if (resolve(process.argv[1] ?? '') === fileURLToPath(import.meta.url)) {
  main();
}
