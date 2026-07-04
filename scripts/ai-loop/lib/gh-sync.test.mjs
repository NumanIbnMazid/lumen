import assert from 'node:assert/strict';
import test from 'node:test';
import { buildIssueBody, ticketIssueTitle } from './gh-sync.mjs';

const ticket = {
  id: 'LUM-0999',
  title: 'Example ticket',
  status: 'Ready',
  track: 'operations',
  priority: 'P1',
  path: new URL(
    '../../../docs/project/tickets/operations/LUM-0040-ai-loop-engineering-and-agent-automation.md',
    import.meta.url
  ).pathname,
};

test('ticketIssueTitle includes stable LUM id', () => {
  assert.equal(ticketIssueTitle(ticket), 'LUM-0999 — Example ticket');
});

test('buildIssueBody includes marker and sync command', () => {
  const body = buildIssueBody(ticket);
  assert.match(body, /<!-- lumen-ticket-id: LUM-0999 -->/);
  assert.match(body, /Mirrored from repo-local ticket:/);
  assert.match(body, /pnpm loop:github-sync -- --live/);
  assert.match(body, /\| Status \| Ready \|/);
});
