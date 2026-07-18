import assert from 'node:assert/strict';
import { test } from 'node:test';
import { FakeVendorAdapter, tokensToTurns } from './adapters.mjs';

test('tokensToTurns groups consecutive same-speaker tokens', () => {
  const tokens = [
    { text: 'hi', speaker: 1, start_ms: 0, end_ms: 300 },
    { text: 'there', speaker: 1, start_ms: 300, end_ms: 600 },
    { text: 'hello', speaker: 2, start_ms: 700, end_ms: 1000 },
    { text: 'again', speaker: 1, start_ms: 1100, end_ms: 1400 },
  ];
  const turns = tokensToTurns(tokens);
  assert.equal(turns.length, 3);
  assert.deepEqual(turns[0], { speaker: '1', startMs: 0, endMs: 600 });
  assert.deepEqual(turns[1], { speaker: '2', startMs: 700, endMs: 1000 });
  assert.deepEqual(turns[2], { speaker: '1', startMs: 1100, endMs: 1400 });
});

test('tokensToTurns splits a same-speaker gap > 1s into two turns', () => {
  const turns = tokensToTurns([
    { speaker: 1, start_ms: 0, end_ms: 500 },
    { speaker: 1, start_ms: 2000, end_ms: 2500 }, // 1.5s gap
  ]);
  assert.equal(turns.length, 2);
});

test('tokensToTurns ignores tokens missing speaker or timing', () => {
  const turns = tokensToTurns([
    { text: 'x', start_ms: 0, end_ms: 100 }, // no speaker
    { text: 'y', speaker: 1 }, // no timing
    { text: 'z', speaker: 1, start_ms: 200, end_ms: 300 },
  ]);
  assert.equal(turns.length, 1);
  assert.equal(turns[0].speaker, '1');
});

test('FakeVendorAdapter is available and returns the shared shape', async () => {
  const fake = new FakeVendorAdapter({ transcript: 'hi' });
  assert.equal(fake.available(), true);
  // reads a real file to fail fast on a bad path; use this test file itself
  const out = await fake.transcribe(new URL(import.meta.url).pathname, { language: 'en' });
  assert.equal(out.transcript, 'hi');
  assert.ok(Array.isArray(out.turns));
});
