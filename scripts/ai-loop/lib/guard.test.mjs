import assert from 'node:assert/strict';
import test from 'node:test';
import { assertionIntegrityOk, checkDiffScope, scanSecrets, shannonEntropy } from './guard.mjs';
import { globToRegExp, minimatch } from './minimatch.mjs';

// --- minimatch ---

test('minimatch handles **, *, literal', () => {
  assert.ok(minimatch('scripts/ai-loop/run.mjs', 'scripts/ai-loop/**'));
  assert.ok(minimatch('docs/project/x.md', 'docs/**/*.md'));
  assert.ok(minimatch('a/b.md', 'a/*.md'));
  assert.equal(minimatch('a/b/c.md', 'a/*.md'), false); // * does not cross /
  assert.equal(minimatch('src/app.ts', 'scripts/ai-loop/**'), false);
});

test('globToRegExp escapes regex metachars', () => {
  assert.ok(globToRegExp('a.b+c').test('a.b+c'));
  assert.equal(globToRegExp('a.b').test('axb'), false);
});

// --- checkDiffScope ---

test('rejects when no globs declared (fail closed)', () => {
  const r = checkDiffScope(['a.md'], []);
  assert.equal(r.ok, false);
  assert.match(r.reason, /undeclared/);
});

test('allows files inside declared globs', () => {
  const r = checkDiffScope(['docs/project/a.md', 'docs/project/b.md'], ['docs/project/**']);
  assert.equal(r.ok, true);
  assert.equal(r.offending.length, 0);
});

test('rejects files outside declared globs', () => {
  const r = checkDiffScope(['docs/project/a.md', 'apps/desktop/src/main.rs'], ['docs/project/**']);
  assert.equal(r.ok, false);
  assert.deepEqual(r.offending, ['apps/desktop/src/main.rs']);
});

test('size cap is a soft spot-check signal, never a hard reject on its own', () => {
  const r = checkDiffScope(['docs/a.md'], ['docs/**'], { changedLines: 999, softSizeCap: 400 });
  assert.equal(r.ok, true); // in-scope, so allowed
  assert.equal(r.spotCheck, true); // but flagged for a look
});

// --- assertionIntegrityOk ---

test('accepts when assertions increase or hold', () => {
  assert.equal(assertionIntegrityOk('assert(a)', 'assert(a)\nassert(b)').ok, true);
  assert.equal(assertionIntegrityOk('expect(x).toBe(1)', 'expect(x).toBe(1)').ok, true);
});

test('rejects when assertions are weakened/deleted', () => {
  const before = 'assert(a)\nassert(b)\nexpect(c).toEqual(1)';
  const after = 'assert(a)';
  const r = assertionIntegrityOk(before, after);
  assert.equal(r.ok, false);
  assert.match(r.reason, /dropped/);
});

// --- scanSecrets ---

test('flags known secret patterns', () => {
  // Build secret-shaped strings at runtime so no literal token lives in the repo.
  const fakeGh = `ghp_${'a'.repeat(36)}`;
  const fakeAws = `AKIA${'ABCDEFGHIJKLMNOP'}`;
  assert.equal(scanSecrets(`token = "${fakeGh}"`).clean, false);
  assert.equal(scanSecrets(fakeAws).clean, false);
  assert.equal(scanSecrets('-----BEGIN OPENSSH PRIVATE KEY-----').clean, false);
});

test('clean text passes', () => {
  assert.equal(scanSecrets('just a normal commit touching docs and fixtures').clean, true);
  assert.equal(scanSecrets('').clean, true);
});

test('shannonEntropy is higher for random-looking tokens', () => {
  assert.ok(shannonEntropy('aaaaaaaa') < shannonEntropy('a8Fk2Lp9Qz'));
});
