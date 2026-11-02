import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const prerequisites = 'https://v2.tauri.app/start/prerequisites/';

function probe(command, args) {
  const result = spawnSync(command, args, { encoding: 'utf8', timeout: 5000, windowsHide: true });
  return { ok: !result.error && result.status === 0, output: result.stdout ?? '' };
}

export function diagnose({
  platform = process.platform,
  nodeVersion = process.versions.node,
  run = probe,
  exists = existsSync,
  workspace = root,
  pnpmPath = process.env.npm_execpath,
} = {}) {
  const checks = [];
  function version(name, result, minimum, fix) {
    const match = result.output.match(/(?:^|\s|v)(\d+)\.(\d+)\.(\d+)/);
    const valid =
      result.ok &&
      match &&
      (Number(match[1]) > minimum[0] ||
        (Number(match[1]) === minimum[0] && Number(match[2]) >= minimum[1]));
    checks.push({
      name,
      status: valid ? 'pass' : 'missing',
      detail: valid ? match[0].trim() : fix,
    });
  }
  version('Node.js', { ok: true, output: nodeVersion }, [20, 0], 'Install Node.js 20 or newer.');
  // Corepack provides a .cmd shim on Windows; invoke it via Node, never through a shell.
  version(
    'pnpm',
    pnpmPath ? run(process.execPath, [pnpmPath, '--version']) : { ok: false, output: '' },
    [9, 0],
    'Install pnpm 9 or newer, then run pnpm run doctor.'
  );
  version('Rust', run('rustc', ['--version']), [1, 89], 'Install Rust 1.89 or newer with rustup.');
  version('Cargo', run('cargo', ['--version']), [1, 89], 'Install Cargo with the Rust toolchain.');
  const installed =
    exists(resolve(workspace, 'node_modules')) &&
    exists(resolve(workspace, 'apps/desktop/node_modules/@tauri-apps/cli/package.json'));
  checks.push({
    name: 'Workspace dependencies',
    status: installed ? 'pass' : 'missing',
    detail: installed ? 'Local Tauri CLI is installed.' : 'Run pnpm install --frozen-lockfile.',
  });
  if (platform === 'darwin') {
    const xcode = run('xcode-select', ['-p']);
    checks.push({
      name: 'Apple build tools',
      status: xcode.ok ? 'pass' : 'missing',
      detail: xcode.ok
        ? 'Xcode developer directory is configured.'
        : 'Install Xcode Command Line Tools: xcode-select --install',
    });
  } else {
    checks.push({
      name: 'Platform build tools',
      status: 'unknown',
      detail:
        platform === 'win32'
          ? `Check C++ Build Tools and WebView2: ${prerequisites}`
          : platform === 'linux'
            ? `Check your distribution’s WebKit/GTK build packages: ${prerequisites}`
            : `Platform ${platform} has not been validated. See ${prerequisites}`,
    });
  }
  return checks;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const checks = diagnose();
  console.log('Lumen personal startup prerequisites (read-only)');
  for (const check of checks) console.log(`[${check.status}] ${check.name}: ${check.detail}`);
  console.log(
    '\nThis checks tool presence, not native linking, recording permissions, provider access or backup upload.'
  );
  console.log('Next: pnpm start. Optional services are not needed for personal use.');
  process.exitCode = checks.some((check) => check.status === 'missing') ? 1 : 0;
}
