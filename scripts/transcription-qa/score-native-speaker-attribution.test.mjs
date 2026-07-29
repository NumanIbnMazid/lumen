import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  optimalClusterMapping,
  scoreNativeSpeakerAttribution,
} from './score-native-speaker-attribution.mjs';

test('finds the maximum one-to-one cluster mapping', () => {
  const mapping = optimalClusterMapping(
    ['cluster-1', 'cluster-2'],
    ['A', 'B'],
    new Map([
      [
        'cluster-1',
        new Map([
          ['A', 100],
          ['B', 900],
        ]),
      ],
      [
        'cluster-2',
        new Map([
          ['A', 800],
          ['B', 50],
        ]),
      ],
    ])
  );
  assert.deepEqual(Object.fromEntries(mapping), {
    'cluster-1': 'B',
    'cluster-2': 'A',
  });
});

test('scores mapped rows correct and provisional/null rows unattributed', () => {
  const score = scoreNativeSpeakerAttribution({
    report: {
      speakers: [
        { id: 'p1', match_source: 'acoustic' },
        { id: 'p2', match_source: 'provisional' },
      ],
      segments: [
        { start_ms: 0, end_ms: 1000, speaker_id: 'p1' },
        { start_ms: 1000, end_ms: 2000, speaker_id: 'p2' },
        { start_ms: 2000, end_ms: 3000, speaker_id: null },
      ],
    },
    wordTruth: [
      { speaker: 'A', start: 0, end: 1 },
      { speaker: 'B', start: 1, end: 2 },
      { speaker: 'B', start: 2, end: 3 },
    ],
  });

  assert.equal(score.scoredSpeechMs, 3000);
  assert.equal(score.correctMs, 1000);
  assert.equal(score.confusedMs, 0);
  assert.equal(score.unattributedMs, 2000);
  assert.equal(score.correctShare, 1 / 3);
  assert.equal(score.unattributedShare, 2 / 3);
  assert.deepEqual(score.clusterMapping, { p1: 'A' });
});

test('counts an extra visible cluster as confused rather than unattributed', () => {
  const score = scoreNativeSpeakerAttribution({
    report: {
      speakers: [
        { id: 'p1', match_source: 'acoustic' },
        { id: 'extra', match_source: 'acoustic' },
      ],
      segments: [
        { start_ms: 0, end_ms: 1000, speaker_id: 'p1' },
        { start_ms: 1000, end_ms: 2000, speaker_id: 'extra' },
      ],
    },
    wordTruth: [
      { speaker: 'A', start: 0, end: 1 },
      { speaker: 'A', start: 1, end: 2 },
    ],
  });

  assert.equal(score.correctMs, 1000);
  assert.equal(score.confusedMs, 1000);
  assert.equal(score.unattributedMs, 0);
  assert.equal(score.unmappedVisibleClusters, 1);
});

test('assigns an overlap row to the truth speaker with the most speech in that row', () => {
  const score = scoreNativeSpeakerAttribution({
    report: {
      speakers: [{ id: 'p1', match_source: 'acoustic' }],
      segments: [{ start_ms: 0, end_ms: 1000, speaker_id: 'p1' }],
    },
    wordTruth: [
      { speaker: 'A', start: 0, end: 1 },
      { speaker: 'B', start: 0.25, end: 0.75 },
    ],
  });
  assert.equal(score.scoredSpeechMs, 1000);
  assert.equal(score.correctMs, 1000);
  assert.equal(score.method, 'dominant_truth_speaker_per_product_row');
});
