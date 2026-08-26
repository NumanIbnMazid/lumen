import assert from 'node:assert/strict';
import { test } from 'node:test';
import { foldSpokenNumbers, normalizeMeetingConventions } from './meeting-conventions.mjs';

test('drops explicit cut-off fragments and common AMI fillers/backchannels', () => {
  assert.equal(
    normalizeMeetingConventions('Um yeah the charac- price is, uh, twenty five Euros.'),
    'the price is 25 euros'
  );
});

test('folds common cardinal number phrases deterministically', () => {
  assert.equal(
    foldSpokenNumbers('we need fifty million units in another thirty minutes'),
    'we need 50000000 units in another 30 minutes'
  );
  assert.equal(foldSpokenNumbers('one hundred and twenty five'), '125');
});

test('does not drop content words that can look conversational', () => {
  assert.equal(
    normalizeMeetingConventions('The right button is okay for the design.'),
    'the right button is okay for the design'
  );
});

test('normalization is idempotent', () => {
  const once = normalizeMeetingConventions('Uh, twenty five Euros, mm-hmm.');
  assert.equal(normalizeMeetingConventions(once), once);
});
