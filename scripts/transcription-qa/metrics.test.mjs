import assert from 'node:assert/strict';
import test from 'node:test';
import {
  characterErrorRate,
  normalizeTranscript,
  percentile,
  summarizeFixture,
  wordErrorRate,
} from './metrics.mjs';

test('normalizes punctuation and spacing without dropping letters', () => {
  assert.equal(normalizeTranscript(' Hello,   Lumen! '), 'hello lumen');
});

test('computes word and character error rates', () => {
  assert.equal(wordErrorRate('hello brave world', 'hello world'), 1 / 3);
  assert.equal(characterErrorRate('abc', 'adc'), 1 / 3);
});

test('computes interpolated percentiles', () => {
  assert.equal(percentile([100, 200, 300], 50), 200);
  assert.equal(percentile([100, 200, 300], 95), 290);
});

test('summarizes fixture and applies thresholds', () => {
  const result = summarizeFixture({
    fixtureId: 'unit-fixture',
    plan: 'pro',
    region: 'us1',
    language: 'en',
    latencyMode: 'balanced',
    accuracyMode: 'enhanced',
    segments: [
      {
        reference: 'one two three',
        hypothesis: 'one two three',
        audioEndMs: 1000,
        captionFinalizedAtMs: 1400,
      },
      {
        reference: 'four five',
        hypothesis: 'four six',
        audioEndMs: 2000,
        captionFinalizedAtMs: 2700,
      },
    ],
    thresholds: { maxWer: 0.25, maxCer: 0.3, maxP50LatencyMs: 600, maxP95LatencyMs: 700 },
  });
  assert.equal(result.pass, true);
  assert.equal(result.metrics.segmentCount, 2);
  assert.equal(result.metrics.wer, 0.2);
  assert.equal(result.metrics.p50LatencyMs, 550);
});
