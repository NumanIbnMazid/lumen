import assert from 'node:assert/strict';
import test from 'node:test';
import {
  classifyResult,
  estimateTokens,
  parseResetHint,
  retryDelaySeconds,
  shouldCheckpoint,
} from './budget.mjs';

test('detects rate limit with reset hint -> wait', () => {
  const r = classifyResult({ exitCode: 1, stderr: 'HTTP 429 rate limit; retry-after: 30' });
  assert.equal(r.outcome, 'wait');
  assert.equal(r.reason, 'rate_or_credit_limit');
  assert.deepEqual(r.resetHint, { kind: 'seconds', value: 30 });
});

test('detects credit exhaustion without reset -> notify', () => {
  const r = classifyResult({ exitCode: 1, stderr: 'Your credits are exhausted.' });
  assert.equal(r.outcome, 'notify');
  assert.equal(r.reason, 'rate_or_credit_limit');
});

test('detects auth/credentials -> notify', () => {
  const r = classifyResult({ exitCode: 1, stderr: 'Error: invalid api key' });
  assert.equal(r.outcome, 'notify');
  assert.equal(r.reason, 'auth_or_credentials');
});

test('network transient -> wait with backoff', () => {
  const r = classifyResult({ exitCode: 1, stderr: 'getaddrinfo ENOTFOUND api' });
  assert.equal(r.outcome, 'wait');
  assert.equal(r.resetHint.value, 60);
});

test('success -> ok', () => {
  const r = classifyResult({ exitCode: 0, stdout: 'done' });
  assert.equal(r.outcome, 'ok');
});

test('parseResetHint handles iso and relative', () => {
  assert.deepEqual(parseResetHint('resets at 2026-07-05T18:00:00Z'), {
    kind: 'iso',
    value: '2026-07-05T18:00:00Z',
  });
  assert.deepEqual(parseResetHint('quota resets in 2h'), { kind: 'seconds', value: 7200 });
});

test('retryDelaySeconds adds buffer', () => {
  assert.equal(retryDelaySeconds({ kind: 'seconds', value: 30 }, Date.now(), 120), 150);
  const now = Date.parse('2026-07-05T17:00:00Z');
  assert.equal(retryDelaySeconds({ kind: 'iso', value: '2026-07-05T17:10:00Z' }, now, 0), 600);
});

test('estimateTokens and shouldCheckpoint', () => {
  assert.equal(estimateTokens('abcd'), 1);
  assert.equal(shouldCheckpoint(85, 100), true);
  assert.equal(shouldCheckpoint(50, 100), false);
  assert.equal(shouldCheckpoint(50, 0), false);
});
