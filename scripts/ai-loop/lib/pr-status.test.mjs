import assert from 'node:assert/strict';
import test from 'node:test';
import {
  extractLumIds,
  extractLumIdsFromPullRequest,
  normalizeStatus,
  statusForPullRequestEvent,
} from './pr-status.mjs';

test('extractLumIds deduplicates and sorts stable ticket ids', () => {
  assert.deepEqual(extractLumIds('Refs LUM-0044, LUM-0030, and LUM-0044'), [
    'LUM-0030',
    'LUM-0044',
  ]);
});

test('normalizeStatus accepts CLI-friendly status casing', () => {
  assert.equal(normalizeStatus('in-review'), 'In Review');
  assert.equal(normalizeStatus('DONE'), 'Done');
  assert.equal(normalizeStatus('unknown'), null);
});

test('statusForPullRequestEvent maps lifecycle to project status', () => {
  assert.equal(
    statusForPullRequestEvent({ action: 'opened', pull_request: { draft: false } }),
    'In Review'
  );
  assert.equal(
    statusForPullRequestEvent({ action: 'opened', pull_request: { draft: true } }),
    'In Progress'
  );
  assert.equal(
    statusForPullRequestEvent({ action: 'closed', pull_request: { merged: true } }),
    'Done'
  );
  assert.equal(
    statusForPullRequestEvent({ action: 'closed', pull_request: { merged: false } }),
    null
  );
});

test('extractLumIdsFromPullRequest scans title, body, and branch', () => {
  const ids = extractLumIdsFromPullRequest({
    title: 'Ship board sync',
    body: 'Refs LUM-0044',
    head: { ref: 'feat/LUM-0040-loop-runner' },
  });
  assert.deepEqual(ids, ['LUM-0040', 'LUM-0044']);
});
