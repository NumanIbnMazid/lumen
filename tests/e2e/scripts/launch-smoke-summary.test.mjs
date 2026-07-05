import assert from 'node:assert/strict';
import test from 'node:test';
import { summarizeReport } from './launch-smoke-summary.mjs';

test('summarizeReport extracts blockers, warnings, and skips', () => {
  const summary = summarizeReport({
    startedAt: '2026-07-05T00:00:00Z',
    durationMs: 12,
    config: { mutating: false },
    summary: { pass: 1, warn: 1, skip: 1, fail: 1 },
    results: [
      { id: 'ok', status: 'pass' },
      { id: 'warn', status: 'warn', error: 'missing vendor' },
      { id: 'skip', status: 'skip', detail: 'mutating disabled' },
      { id: 'fail', status: 'fail', error: 'api down' },
    ],
  });
  assert.deepEqual(summary.blockers, [{ id: 'fail', error: 'api down' }]);
  assert.deepEqual(summary.warnings, [{ id: 'warn', error: 'missing vendor' }]);
  assert.deepEqual(summary.skipped, [{ id: 'skip', detail: 'mutating disabled' }]);
});
