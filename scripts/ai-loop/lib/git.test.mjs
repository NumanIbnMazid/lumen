import assert from 'node:assert/strict';
import test from 'node:test';
import { parseNameOnly, parseNumstatLines, parsePorcelain } from './git.mjs';

test('parsePorcelain extracts paths, handling status codes and renames', () => {
  const out = [
    ' M scripts/ai-loop/run.mjs',
    '?? scripts/ai-loop/lib/policy.mjs',
    'R  old/name.md -> docs/new/name.md',
    '',
  ].join('\n');
  assert.deepEqual(parsePorcelain(out), [
    'scripts/ai-loop/run.mjs',
    'scripts/ai-loop/lib/policy.mjs',
    'docs/new/name.md',
  ]);
  assert.deepEqual(parsePorcelain(''), []);
});

test('parseNameOnly splits and trims', () => {
  assert.deepEqual(parseNameOnly('a.md\nb.ts\n\n'), ['a.md', 'b.ts']);
  assert.deepEqual(parseNameOnly(''), []);
});

test('parseNumstatLines sums added + deleted, treating - as 0', () => {
  const out = ['10\t2\tfile.ts', '-\t-\tbinary.png', '3\t0\tother.md'].join('\n');
  assert.equal(parseNumstatLines(out), 15);
  assert.equal(parseNumstatLines(''), 0);
});
