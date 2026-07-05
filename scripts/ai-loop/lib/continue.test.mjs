import assert from 'node:assert/strict';
import test from 'node:test';
import { decideContinue } from './continue.mjs';

test('turn_complete continues', () => {
  assert.equal(decideContinue('turn_complete').continue, true);
});

test('gated / none / blocked / budget_stop stop with a reason', () => {
  for (const ev of ['gated', 'none', 'blocked', 'budget_stop']) {
    const d = decideContinue(ev);
    assert.equal(d.continue, false, `${ev} should stop`);
    assert.ok(d.reason.length > 0);
  }
});

test('guard_reject / commit_failed stop (tree left dirty)', () => {
  assert.equal(decideContinue('guard_reject').continue, false);
  assert.equal(decideContinue('commit_failed').continue, false);
});

test('unknown / null event stops safely', () => {
  assert.equal(decideContinue(null).continue, false);
  assert.equal(decideContinue('weird').continue, false);
});
