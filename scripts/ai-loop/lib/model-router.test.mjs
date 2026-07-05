import assert from 'node:assert/strict';
import test from 'node:test';
import { MODEL_IDS, modelOverride, selectModel, stepDown } from './model-router.mjs';

test('green standard work uses sonnet', () => {
  const r = selectModel({ risk: 'green', skill: 'implement', title: 'Document run-log' });
  assert.equal(r.tier, 'sonnet');
  assert.equal(r.model, MODEL_IDS.sonnet);
});

test('trivial green work uses haiku', () => {
  const r = selectModel({ risk: 'green', skill: 'implement', title: 'Fix typo in changelog' });
  assert.equal(r.tier, 'haiku');
});

test('red P0 implementation uses fable; red P2 uses opus', () => {
  assert.equal(selectModel({ risk: 'red', skill: 'implement', priority: 'P0' }).tier, 'fable');
  assert.equal(selectModel({ risk: 'red', skill: 'implement', priority: 'P2' }).tier, 'opus');
});

test('deep-reasoning skills use fable (P0/P1) or opus', () => {
  assert.equal(selectModel({ skill: 'plan-eng-review', priority: 'P0' }).tier, 'fable');
  assert.equal(selectModel({ skill: 'office-hours', priority: 'P2' }).tier, 'opus');
});

test('moderate skills use opus', () => {
  assert.equal(selectModel({ skill: 'investigate', risk: 'red' }).tier, 'opus');
});

test('low daily budget steps the tier down one (token efficiency)', () => {
  const full = selectModel({
    risk: 'red',
    skill: 'implement',
    priority: 'P2',
    dailyRemainingFraction: 1,
  });
  const low = selectModel({
    risk: 'red',
    skill: 'implement',
    priority: 'P2',
    dailyRemainingFraction: 0.1,
  });
  assert.equal(full.tier, 'opus');
  assert.equal(low.tier, 'sonnet'); // stepped down
  assert.match(low.rationale, /budget low/);
});

test('budget guard never drops below haiku', () => {
  const r = selectModel({
    risk: 'green',
    skill: 'implement',
    title: 'typo',
    dailyRemainingFraction: 0.01,
  });
  assert.equal(r.tier, 'haiku');
});

test('stepDown clamps at haiku', () => {
  assert.equal(stepDown('sonnet'), 'haiku');
  assert.equal(stepDown('haiku'), 'haiku');
  assert.equal(stepDown('fable', 2), 'sonnet');
});

test('modelOverride: tier name → id, raw id passthrough, none → null', () => {
  assert.equal(modelOverride({}, ['--model', 'opus']), MODEL_IDS.opus);
  assert.equal(modelOverride({ LUMEN_LOOP_MODEL: 'fable' }, []), MODEL_IDS.fable);
  assert.equal(modelOverride({ LUMEN_LOOP_MODEL: 'claude-custom-x' }, []), 'claude-custom-x');
  assert.equal(modelOverride({}, []), null);
});
