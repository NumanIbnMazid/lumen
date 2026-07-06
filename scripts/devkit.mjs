#!/usr/bin/env node
// Locator shim: find the installed agentic-dev-kit runner and exec one of its
// scripts against this project. Lets `pnpm loop*` and CI invoke devkit without
// vendoring the runner into this repo. The kit installs to ~/.agentic-dev-kit
// (or $DEVKIT_HOME) via https://github.com/numanibnmazid/agentic-dev-kit.
//
//   node scripts/devkit.mjs <runner-script.mjs> [args...]
import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

const roots = [
  process.env.DEVKIT_HOME && join(process.env.DEVKIT_HOME, 'plugins/devkit/runner'),
  process.env.DEVKIT_RUNNER,
  join(homedir(), '.agentic-dev-kit/plugins/devkit/runner'),
].filter(Boolean);

const runner = roots.find((r) => existsSync(r));
if (!runner) {
  console.error(
    'agentic-dev-kit is not installed.\n' +
      'Install: curl -fsSL https://raw.githubusercontent.com/numanibnmazid/agentic-dev-kit/main/install.sh | bash\n' +
      '(or set DEVKIT_HOME / DEVKIT_RUNNER to an existing checkout)'
  );
  process.exit(127);
}

const [script, ...rest] = process.argv.slice(2);
if (!script) {
  console.error('usage: node scripts/devkit.mjs <runner-script.mjs> [args...]');
  process.exit(2);
}

// Inject --project <repo root> unless the caller already passed one.
const hasProject = rest.includes('--project');
const args = [join(runner, script), ...(hasProject ? [] : ['--project', process.cwd()]), ...rest];
const res = spawnSync('node', args, { stdio: 'inherit' });
process.exit(res.status ?? 1);
