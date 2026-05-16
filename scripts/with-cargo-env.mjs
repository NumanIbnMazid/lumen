#!/usr/bin/env node
/**
 * Windows: keep Rust artifacts under %LOCALAPPDATA% (not OneDrive-synced repos) and
 * build with CARGO_BUILD_JOBS=1 to avoid proc-macro races (rust-lang/cargo#15137).
 *
 * Usage (from package.json): node scripts/with-cargo-env.mjs turbo build
 */
import { spawnSync } from 'node:child_process';
import { homedir, platform } from 'node:os';
import { join } from 'node:path';

const env = { ...process.env };

if (platform() === 'win32') {
  if (!env.CARGO_TARGET_DIR) {
    const base = env.LOCALAPPDATA ?? join(homedir(), 'AppData', 'Local');
    env.CARGO_TARGET_DIR = join(base, 'lumen', 'cargo-target');
  }
  if (!env.CARGO_BUILD_JOBS) {
    env.CARGO_BUILD_JOBS = '1';
  }
}

const argv = process.argv.slice(2);
const cmd = argv[0] ?? 'turbo';
const cmdArgs = argv.slice(1);
const finalArgs = cmdArgs.length > 0 ? cmdArgs : ['build'];

const result = spawnSync(cmd, finalArgs, {
  stdio: 'inherit',
  shell: platform() === 'win32',
  env,
});

process.exit(result.status === null ? 1 : result.status);
