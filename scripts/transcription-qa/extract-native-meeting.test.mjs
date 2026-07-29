import assert from 'node:assert/strict';
import { test } from 'node:test';
import { buildNativeMeetingReport, parseSqliteJson } from './extract-native-meeting.mjs';

test('parses sqlite JSON output including the empty-result case', () => {
  assert.deepEqual(parseSqliteJson(''), []);
  assert.deepEqual(parseSqliteJson('[{"id":"m1"}]\n'), [{ id: 'm1' }]);
});

test('builds transcript and terminal-visible speaker counts without counting provisional rows', () => {
  const report = buildNativeMeetingReport({
    meeting: {
      id: 'm1',
      status: 'stopped',
      duration_ms: 3000,
      declared_language: 'en',
      detected_language: 'en',
    },
    segments: [
      {
        id: 'z',
        start_ms: 2000,
        end_ms: 3000,
        text: 'Third.',
        speaker_id: 'missing',
      },
      {
        id: 'a',
        start_ms: 0,
        end_ms: 1000,
        text: 'First',
        speaker_id: 'durable',
      },
      {
        id: 'b',
        start_ms: 1000,
        end_ms: 2000,
        text: 'second',
        speaker_id: 'provisional',
      },
      {
        id: 'n',
        start_ms: 3000,
        end_ms: 3200,
        text: 'tail',
        speaker_id: null,
      },
    ],
    speakers: [
      { id: 'durable', label: 'A1', match_source: 'acoustic' },
      { id: 'provisional', label: 'A2', match_source: 'provisional' },
    ],
    transcriptDocument: {
      segments: [
        {
          id: 'a',
          lexical_evidence: [{ text: 'First', start_ms: 0, end_ms: 900, score: 0.99 }],
        },
      ],
      streamEvidence: {
        completion_state: 'complete',
        completion_reason: 'soniox_finalize_ack',
      },
    },
  });

  assert.equal(report.hypothesis, 'First second Third. tail');
  assert.deepEqual(report.counts, {
    persistedRows: 4,
    usedSpeakerIds: 3,
    nullSpeakerRows: 1,
    provisionalSpeakerRows: 1,
    danglingSpeakerRows: 1,
    terminalVisibleSpeakerCount: 2,
  });
  assert.deepEqual(report.coverage, { startMs: 0, endMs: 3200 });
  assert.equal(report.completion.state, 'complete');
  assert.equal(report.completion.reason, 'soniox_finalize_ack');
  assert.deepEqual(report.segments[0].lexical_evidence, [
    { text: 'First', start_ms: 0, end_ms: 900, score: 0.99 },
  ]);
  assert.equal(report.segments[1].lexical_evidence, undefined);
});

test('rejects a report without a meeting instead of silently scoring an empty database', () => {
  assert.throws(
    () =>
      buildNativeMeetingReport({
        meeting: null,
        segments: [],
        speakers: [],
        transcriptDocument: null,
      }),
    /meeting is required/
  );
});
