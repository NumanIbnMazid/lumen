import assert from 'node:assert/strict';
import test from 'node:test';
import { buildExecutorCommand, resolveExecutor, runExecutor } from './executor.mjs';

test('resolveExecutor default is claude', () => {
  assert.equal(resolveExecutor({}, []), 'claude');
});

test('resolveExecutor: flag > env > default, unknown clamps to claude', () => {
  assert.equal(resolveExecutor({ LUMEN_LOOP_EXECUTOR: 'openclaw' }, []), 'openclaw');
  assert.equal(
    resolveExecutor({ LUMEN_LOOP_EXECUTOR: 'openclaw' }, ['--executor', 'codex']),
    'codex'
  );
  assert.equal(resolveExecutor({}, ['--executor', 'gpt5']), 'claude');
});

test('buildExecutorCommand: claude is headless/non-interactive', () => {
  const { cmd, args } = buildExecutorCommand('claude', 'do the ticket', '/repo');
  assert.equal(cmd, 'claude');
  assert.ok(args.includes('-p'));
  assert.ok(args.includes('do the ticket'));
  assert.ok(args.includes('--output-format'));
  assert.ok(!args.includes('--model')); // no model → flag omitted
});

test('buildExecutorCommand: claude passes --model when given', () => {
  const { args } = buildExecutorCommand('claude', 'ctx', '/repo', 'claude-opus-4-8');
  const i = args.indexOf('--model');
  assert.ok(i >= 0);
  assert.equal(args[i + 1], 'claude-opus-4-8');
});

test('buildExecutorCommand: openclaw uses the lumen agent', () => {
  const { cmd, args } = buildExecutorCommand('openclaw', 'ctx', '/repo');
  assert.equal(cmd, 'openclaw');
  assert.deepEqual(args, ['agent', '--agent', 'lumen', '--message', 'ctx', '--json']);
});

test('buildExecutorCommand: codex passes cwd', () => {
  const { cmd, args } = buildExecutorCommand('codex', 'ctx', '/repo');
  assert.equal(cmd, 'codex');
  assert.ok(args.includes('-C'));
  assert.ok(args.includes('/repo'));
});

test('runExecutor dry-run never spawns; previews the command', () => {
  const r = runExecutor({ bundle: 'ctx', cwd: '/repo', live: false, executor: 'claude' });
  assert.equal(r.spawned, false);
  assert.equal(r.dryRun, true);
  assert.equal(r.cmd, 'claude');
});
