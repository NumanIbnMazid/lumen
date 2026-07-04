import assert from 'node:assert/strict';
import test from 'node:test';
import { parseTicket, selectNextTicket } from './board.mjs';

const tickets = [
  { id: 'LUM-0100', title: 'a', status: 'Todo', priority: 'P0' },
  { id: 'LUM-0101', title: 'b', status: 'Ready', priority: 'P1' },
  { id: 'LUM-0102', title: 'c', status: 'Ready', priority: 'P0' },
  { id: 'LUM-0103', title: 'd', status: 'In Progress', priority: 'P2' },
  { id: 'LUM-0104', title: 'e', status: 'Done', priority: 'P0' },
];

test('prefers In Progress over Ready', () => {
  const next = selectNextTicket(tickets);
  assert.equal(next.id, 'LUM-0103');
});

test('within Ready, prefers higher priority then id', () => {
  const readyOnly = tickets.filter((t) => t.status !== 'In Progress');
  const next = selectNextTicket(readyOnly);
  assert.equal(next.id, 'LUM-0102');
});

test('ignores non-actionable statuses', () => {
  const inactive = tickets.filter((t) => ['Todo', 'Done'].includes(t.status));
  assert.equal(selectNextTicket(inactive), null);
});

test('onlyId selects a specific ticket regardless of status', () => {
  const next = selectNextTicket(tickets, { onlyId: 'LUM-0100' });
  assert.equal(next.id, 'LUM-0100');
});

test('parseTicket falls back to filename id for legacy # LUM headings', () => {
  const parsed = parseTicket(
    new URL(
      '../../../docs/project/tickets/cloud-platform/LUM-0001-production-auth-fail-closed.md',
      import.meta.url
    ).pathname
  );
  assert.equal(parsed.id, 'LUM-0001');
  assert.equal(parsed.title, 'Production auth must fail closed');
  assert.equal(parsed.status, 'Done');
});
