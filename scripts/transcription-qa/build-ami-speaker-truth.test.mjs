import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  compareAgainstOldTruth,
  coveredWithin,
  measureWhere,
  mergeIntoTurns,
  mergeSpans,
  parseWordsXml,
  quantile,
  speakerCountSteps,
  toMs,
} from './build-ami-speaker-truth.mjs';

// ── token extraction ─────────────────────────────────────────────────────────

const SAMPLE = `<?xml version="1.0" encoding="ISO-8859-1" standalone="yes"?>
<nite:root nite:id="X.A.words" xmlns:nite="http://nite.sourceforge.net/">
   <w nite:id="w0" starttime="1.00" endtime="1.30">Hi</w>
   <w nite:id="w1" starttime="1.30" endtime="1.30" punc="true">,</w>
   <vocalsound nite:id="v0" starttime="1.30" endtime="1.40" type="laugh"/>
   <w nite:id="w2" starttime="1.40" endtime="1.90" trunc="true">every-</w>
   <disfmarker nite:id="d0" starttime="1.90" endtime="1.90"/>
   <gap nite:id="g0" starttime="1.90" endtime="2.00" reason="inaudible"/>
   <w nite:id="w3" starttime="2.00" endtime="2.00">zero</w>
   <w nite:id="w4" starttime="3.00" endtime="2.50">reversed</w>
   <w nite:id="w5" starttime="" endtime="4.0">missing</w>
   <w nite:id="w6" starttime="NaN" endtime="4.5">nan</w>
   <w nite:id="w7" starttime="5.0" endtime="5.4">last</w>
</nite:root>
`;

test('keeps only real word tokens and counts every skip reason', () => {
  const { words, skipped, otherTags } = parseWordsXml(SAMPLE, 'A');
  assert.deepEqual(
    words.map((w) => [w.speaker, w.start, w.end]),
    [
      ['A', 1000, 1300],
      ['A', 1400, 1900],
      ['A', 5000, 5400],
    ]
  );
  assert.equal(skipped.punctuation, 1);
  assert.equal(skipped.nonPositiveDuration, 2); // zero-duration and reversed
  assert.equal(skipped.badTime, 2); // empty string and NaN
  assert.deepEqual(otherTags, { 'nite:root': 1, vocalsound: 1, disfmarker: 1, gap: 1 });
});

test('truncated words are real speech and are kept', () => {
  const { words } = parseWordsXml(
    '<w nite:id="a" starttime="0" endtime="0.2" trunc="true">wha-</w>',
    'B'
  );
  assert.equal(words.length, 1);
});

test('parsing is order-independent of the shared regex state (repeatable)', () => {
  const a = parseWordsXml(SAMPLE, 'A');
  const b = parseWordsXml(SAMPLE, 'A');
  assert.deepEqual(a.words, b.words);
  assert.deepEqual(a.skipped, b.skipped);
});

// ── turn merge ───────────────────────────────────────────────────────────────

test('merges a speaker across sub-threshold gaps and splits on the threshold', () => {
  const words = [
    { speaker: 'A', start: 0, end: 300 },
    { speaker: 'A', start: 700, end: 1000 }, // 400 ms gap → same turn
    { speaker: 'A', start: 1600, end: 1900 }, // 600 ms gap → new turn
  ];
  const turns = mergeIntoTurns(words, toMs(0.5));
  assert.deepEqual(turns, [
    { speaker: 'A', start: 0, end: 1000 },
    { speaker: 'A', start: 1600, end: 1900 },
  ]);
});

test('a gap exactly equal to max-gap ends the turn (boundary is exclusive)', () => {
  const words = [
    { speaker: 'A', start: 0, end: 100 },
    { speaker: 'A', start: 600, end: 700 },
  ];
  assert.equal(mergeIntoTurns(words, toMs(0.5)).length, 2);
});

test('turns never merge across speakers and stay globally sorted', () => {
  const words = [
    { speaker: 'A', start: 0, end: 100 },
    { speaker: 'B', start: 120, end: 200 },
    { speaker: 'A', start: 220, end: 300 },
  ];
  const turns = mergeIntoTurns(words, toMs(0.5));
  assert.deepEqual(turns, [
    { speaker: 'A', start: 0, end: 300 },
    { speaker: 'B', start: 120, end: 200 },
  ]);
});

// ── interval algebra ─────────────────────────────────────────────────────────

test('mergeSpans collapses overlapping and touching spans', () => {
  assert.deepEqual(
    mergeSpans([
      { start: 0, end: 10 },
      { start: 10, end: 20 },
      { start: 15, end: 18 },
      { start: 30, end: 40 },
    ]),
    [
      { start: 0, end: 20 },
      { start: 30, end: 40 },
    ]
  );
});

test('speakerCountSteps counts DISTINCT speakers, not stacked intervals', () => {
  const steps = speakerCountSteps([
    { speaker: 'A', start: 0, end: 100 },
    { speaker: 'A', start: 50, end: 150 }, // same speaker → still count 1
    { speaker: 'B', start: 100, end: 200 },
  ]);
  assert.deepEqual(steps, [
    { start: 0, end: 100, count: 1 },
    { start: 100, end: 150, count: 2 },
    { start: 150, end: 200, count: 1 },
  ]);
});

test('back-to-back speakers do not create phantom overlap at the seam', () => {
  const steps = speakerCountSteps([
    { speaker: 'A', start: 0, end: 100 },
    { speaker: 'B', start: 100, end: 200 },
  ]);
  assert.equal(
    measureWhere(steps, steps, (c) => c >= 2),
    0
  );
});

test('measureWhere isolates time that is overlap in A but not in B', () => {
  const a = speakerCountSteps([
    { speaker: 'A', start: 0, end: 1000 },
    { speaker: 'B', start: 400, end: 600 },
  ]);
  const b = speakerCountSteps([
    { speaker: 'A', start: 0, end: 300 },
    { speaker: 'B', start: 400, end: 600 },
  ]);
  assert.equal(
    measureWhere(a, b, (x) => x >= 2),
    200
  );
  assert.equal(
    measureWhere(a, b, (x, y) => x >= 2 && y < 2),
    200
  );
});

test('coveredWithin measures only the intersecting part', () => {
  const spans = [
    { start: 0, end: 100 },
    { start: 400, end: 500 },
  ];
  assert.equal(coveredWithin({ start: 50, end: 450 }, spans), 100);
});

test('quantile interpolates and handles the single-value case', () => {
  assert.equal(quantile([10], 0.5), 10);
  assert.equal(quantile([0, 10], 0.5), 5);
  assert.equal(quantile([0, 10, 20, 30], 0.5), 15);
});

// ── the bias measurement ─────────────────────────────────────────────────────

test('a long segment that hides a pause reports silence and spurious overlap', () => {
  // A's segment claims 0–10 s of continuous speech, but A only says words in
  // 0–2 s and 8–10 s. B interjects at 4–5 s, inside A's pause.
  const oldSegments = [
    { speaker: 'A', start: 0, end: 10_000 },
    { speaker: 'B', start: 4000, end: 5000 },
  ];
  const words = [
    { speaker: 'A', start: 0, end: 2000 },
    { speaker: 'A', start: 8000, end: 10_000 },
    { speaker: 'B', start: 4000, end: 5000 },
  ];
  const bias = compareAgainstOldTruth(oldSegments, words);
  assert.equal(bias.segmentSpanSec, 11); // 10 s + 1 s
  assert.equal(bias.segmentSpeechSec, 5); // 4 s of A + 1 s of B
  assert.equal(bias.segmentSilenceSec, 6);
  assert.equal(bias.overlap.turnLevelSec, 1); // B sits inside A's segment
  assert.equal(bias.overlap.wordLevelSec, 0); // …but inside A's pause
  assert.equal(bias.overlap.spuriousSec, 1);
  assert.equal(bias.overlap.spuriousShare, 1);
});

test('genuine simultaneous speech is NOT counted as spurious overlap', () => {
  const oldSegments = [
    { speaker: 'A', start: 0, end: 10_000 },
    { speaker: 'B', start: 4000, end: 5000 },
  ];
  const words = [
    { speaker: 'A', start: 0, end: 10_000 },
    { speaker: 'B', start: 4000, end: 5000 },
  ];
  const bias = compareAgainstOldTruth(oldSegments, words);
  assert.equal(bias.segmentSilenceSec, 0);
  assert.equal(bias.overlap.turnLevelSec, 1);
  assert.equal(bias.overlap.wordLevelSec, 1);
  assert.equal(bias.overlap.spuriousSec, 0);
});
