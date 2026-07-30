import assert from 'node:assert/strict';
import { test } from 'node:test';
import { scoreNativeNaturalMeeting } from './score-native-natural-meeting.mjs';

test('scores only hypothesis rows intersecting the annotated word-truth span', () => {
  const score = scoreNativeNaturalMeeting({
    report: {
      segments: [
        { start_ms: 0, end_ms: 1000, text: 'one two' },
        { start_ms: 1000, end_ms: 2000, text: 'three' },
        { start_ms: 3000, end_ms: 4000, text: 'unannotated tail' },
      ],
    },
    reference: 'one two three',
    wordTruth: [
      { speaker: 'A', start: 0, end: 1 },
      { speaker: 'A', start: 1, end: 2 },
    ],
  });

  assert.equal(score.raw.wer, 0);
  assert.equal(score.raw.cer, 0);
  assert.equal(score.raw.referenceWords, 3);
  assert.equal(score.raw.hypothesisWords, 3);
  assert.equal(score.excludedRows, 1);
  assert.deepEqual(score.annotatedWindowMs, { start: 0, end: 2000 });
  assert.equal(score.hypothesis, 'one two three');
});

test('includes a row that crosses an annotation boundary and declares that limitation', () => {
  const score = scoreNativeNaturalMeeting({
    report: {
      segments: [{ start_ms: 900, end_ms: 1100, text: 'edge word' }],
    },
    reference: 'edge word',
    wordTruth: [{ speaker: 'A', start: 1, end: 1.05 }],
  });
  assert.equal(score.includedRows, 1);
  assert.equal(score.windowing, 'row_intersection');
});

test('uses lexical timing to trim a coarse row at the annotation boundaries', () => {
  const score = scoreNativeNaturalMeeting({
    report: {
      segments: [
        {
          start_ms: 0,
          end_ms: 3000,
          text: 'outside inside outside',
          lexical_evidence: [
            { text: 'outside', start_ms: 0, end_ms: 900 },
            { text: 'inside', start_ms: 1000, end_ms: 1900 },
            { text: 'outside', start_ms: 2100, end_ms: 2900 },
          ],
        },
      ],
    },
    reference: 'inside',
    wordTruth: [{ speaker: 'A', start: 1, end: 2 }],
  });

  assert.equal(score.raw.wer, 2);
  assert.equal(score.timingTrimmed.raw.wer, 0);
  assert.equal(score.timingTrimmed.lexicalRows, 1);
  assert.equal(score.timingTrimmed.rowFallbacks, 0);
  assert.equal(score.timingTrimmed.hypothesis, 'inside');
});

test('reassembles leading-space token streams without breaking subwords', () => {
  const score = scoreNativeNaturalMeeting({
    report: {
      segments: [
        {
          start_ms: 0,
          end_ms: 1000,
          text: 'descend',
          lexical_evidence: [
            { text: ' desc', start_ms: 0, end_ms: 400 },
            { text: 'end', start_ms: 400, end_ms: 800 },
          ],
        },
      ],
    },
    reference: 'descend',
    wordTruth: [{ speaker: 'A', start: 0, end: 1 }],
  });

  assert.equal(score.timingTrimmed.hypothesis, 'descend');
  assert.equal(score.timingTrimmed.raw.wer, 0);
});

test('reports explicit convention-normalized WER beside raw WER', () => {
  const score = scoreNativeNaturalMeeting({
    report: {
      segments: [{ start_ms: 0, end_ms: 1000, text: '25 Euros' }],
    },
    reference: 'Uh twenty five Euros',
    wordTruth: [{ speaker: 'A', start: 0, end: 1 }],
  });
  assert.ok(score.raw.wer > 0);
  assert.equal(score.conventionNormalized.wer, 0);
  assert.equal(score.conventionNormalized.referenceWords, 2);
  assert.equal(score.conventionNormalized.hypothesisWords, 2);
});

test('rejects missing labels instead of reporting a zero-error empty score', () => {
  assert.throws(
    () => scoreNativeNaturalMeeting({ report: { segments: [] }, reference: '', wordTruth: [] }),
    /reference must not be empty/
  );
});
