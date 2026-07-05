import assert from 'node:assert/strict';
import test from 'node:test';
import { buildContextBundle } from './context.mjs';

const ticket = {
  id: 'LUM-0040',
  title: 'AI Loop Engineering',
  status: 'In Progress',
  track: 'operations',
  priority: 'P0',
  path: 'docs/project/tickets/operations/LUM-0040-ai-loop-engineering-and-agent-automation.md',
};

test('buildContextBundle includes the selected ticket header and loop rules', () => {
  const bundle = buildContextBundle(ticket);
  assert.ok(bundle.includes('LUM-0040 — AI Loop Engineering'));
  assert.ok(bundle.includes('Status: In Progress'));
  assert.ok(bundle.includes('Implement only this ticket. One ticket per loop.'));
  assert.ok(bundle.includes('Never commit secrets. Never auto-merge.'));
});

test('buildContextBundle stays bounded (headLines caps read-first excerpts)', () => {
  const small = buildContextBundle(ticket, { headLines: 5 });
  const big = buildContextBundle(ticket, { headLines: 200 });
  // Fewer head lines must not produce a longer bundle.
  assert.ok(small.length <= big.length);
});

test('buildContextBundle embeds the full ticket body when the file exists', () => {
  const bundle = buildContextBundle(ticket);
  // The real ticket file contains its acceptance-criteria heading.
  assert.ok(bundle.includes('## Full ticket'));
  assert.ok(bundle.includes('Acceptance criteria'));
});
