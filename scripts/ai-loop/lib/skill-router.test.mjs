import assert from 'node:assert/strict';
import test from 'node:test';
import { selectSkill, ticketType } from './skill-router.mjs';

test('ticketType from explicit field', () => {
  assert.equal(ticketType({ type: 'Bug', title: 'whatever' }), 'bug');
});

test('ticketType inferred from title', () => {
  assert.equal(ticketType({ title: 'Fix crash on empty transcript' }), 'bug');
  assert.equal(ticketType({ title: 'Document run-log artifacts' }), 'docs');
  assert.equal(ticketType({ title: 'Add regression fixtures for speakers' }), 'test');
  assert.equal(ticketType({ title: 'Competitive research synthesis' }), 'research');
  assert.equal(ticketType({ title: 'Desktop UI redesign and theme system' }), 'feature');
});

test('In Review ticket routes to review', () => {
  const r = selectSkill({ title: 'x', status: 'In Review' }, { risk: 'green' });
  assert.equal(r.skill, 'review');
});

test('bug routes to investigate', () => {
  const r = selectSkill({ title: 'Fix broken sync', status: 'Ready' }, { risk: 'red' });
  assert.equal(r.skill, 'investigate');
  assert.equal(r.type, 'bug');
});

test('red feature without design doc routes to spec', () => {
  const r = selectSkill(
    { title: 'Payment gateway integration', status: 'Ready' },
    { risk: 'red', hasDesignDoc: false }
  );
  assert.equal(r.skill, 'spec');
});

test('red feature WITH design doc routes to implement', () => {
  const r = selectSkill(
    { title: 'Payment gateway integration', status: 'Ready' },
    { risk: 'red', hasDesignDoc: true }
  );
  assert.equal(r.skill, 'implement');
});

test('green docs ticket routes to implement', () => {
  const r = selectSkill({ title: 'Document run-log', status: 'Ready' }, { risk: 'green' });
  assert.equal(r.skill, 'implement');
  assert.equal(r.type, 'docs');
});

test('research routes to office-hours', () => {
  const r = selectSkill({ title: 'Benchmark analysis', status: 'Ready' }, { risk: 'red' });
  assert.equal(r.skill, 'office-hours');
});
