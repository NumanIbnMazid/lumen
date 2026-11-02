import assert from 'node:assert/strict';
import test from 'node:test';
import { diagnose } from './doctor.mjs';

const good = (command) => ({
  ok: true,
  output: command === 'rustc' || command === 'cargo' ? 'rustc 1.98.0' : '9.15.0',
});

test('doctor gives actionable failures for missing, old and malformed tools without exposing output', () => {
  const checks = diagnose({
    platform: 'darwin',
    pnpmPath: '/synthetic/pnpm.cjs',
    nodeVersion: '18.0.0',
    exists: () => false,
    run: (command) =>
      command === 'rustc'
        ? { ok: true, output: 'rustc 1.88.0' }
        : { ok: false, output: 'SENSITIVE_TOOL_ERROR' },
  });
  assert.ok(checks.every((check) => check.status === 'missing'));
  assert.ok(checks.find((check) => check.name === 'Rust').detail.includes('1.89'));
  assert.ok(!JSON.stringify(checks).includes('SENSITIVE'));
});

test('macOS checks configured tools without installing or invoking providers', () => {
  const calls = [];
  const checks = diagnose({
    platform: 'darwin',
    pnpmPath: '/synthetic/pnpm.cjs',
    nodeVersion: '22.0.0',
    exists: () => true,
    run: (command, args) => {
      calls.push([command, args]);
      return good(command);
    },
  });
  assert.ok(
    checks.filter((check) => check.name !== 'pnpm').every((check) => check.status === 'pass')
  );
  assert.ok(
    calls.every(([command, args]) => args.includes('--version') || command === 'xcode-select')
  );
});

test('platform prerequisites not probed are honestly unknown', () => {
  for (const platform of ['win32', 'linux', 'unrecognised']) {
    const checks = diagnose({ platform, nodeVersion: '22.0.0', exists: () => true, run: good });
    assert.equal(checks.at(-1).status, 'unknown');
  }
});
