#!/usr/bin/env node

import { readFileSync } from 'node:fs';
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
  [
    '.rules/security-and-privacy.mdc',
    ['alwaysApply: true', 'Never commit secrets', 'fail closed'],
  ],
  [
    '.rules/prompt-refinement.mdc',
    ['alwaysApply: true', 'Structured prompt form', 'ASSUMPTIONS'],
  ],
  ['.agent-mode', ['mode:', 'watchdog:']],
  [
    'scripts/agents/session-context.sh',
    ['LUMEN SESSION GOVERNANCE', 'AGENTIC-WORKFLOW.md', 'Ticket-first'],
  ],
  ['.claude/settings.json', ['SessionStart', 'scripts/agents/session-context.sh']],
  ['.gemini/settings.json', ['AGENTS.md']],
  ['AGENTIC-WORKFLOW.md', ['.agent-mode', 'Prompt Refinement Protocol', 'checkpoint.md']],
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
