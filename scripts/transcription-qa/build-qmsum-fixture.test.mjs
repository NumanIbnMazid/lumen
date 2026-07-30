import assert from 'node:assert/strict';
import { test } from 'node:test';
import { buildReference, buildTruth, stripAnnotationMarkers } from './build-qmsum-fixture.mjs';

const SAMPLE = {
  meeting_transcripts: [
    { speaker: 'Project Manager', content: 'Hello {vocalsound} everyone .' },
    { speaker: 'Marketing', content: 'We need {disfmarker} twenty five Euros .' },
    { speaker: 'Project Manager', content: 'Meet again in {gap} thirty minutes .' },
  ],
  general_query_list: [
    { query: 'Summarize the whole meeting.', answer: 'The team discussed price and timing.' },
  ],
  specific_query_list: [
    {
      query: 'What was the price?',
      answer: 'Twenty five Euros.',
      relevant_text_span: [['1', '1']],
    },
  ],
  topic_list: [{ topic: 'Price and timing', relevant_text_span: [['0', '2']] }],
};

test('removes AMI annotation markers without merging adjacent words', () => {
  assert.equal(stripAnnotationMarkers('hello {vocalsound} world {gap} again'), 'hello world again');
});

test('builds the frozen reference as one normalized line with a trailing newline', () => {
  assert.equal(
    buildReference(SAMPLE),
    'Hello everyone . We need twenty five Euros . Meet again in thirty minutes .\n'
  );
});

test('annotation-only turns do not leave doubled spaces in the reference', () => {
  assert.equal(
    buildReference({
      meeting_transcripts: [
        { speaker: 'A', content: 'First .' },
        { speaker: 'B', content: '{vocalsound}' },
        { speaker: 'A', content: 'Second .' },
      ],
    }),
    'First . Second .\n'
  );
});

test('retains human summaries, questions, topics, and ordered speaker roles', () => {
  assert.deepEqual(buildTruth(SAMPLE, 'TS3004a'), {
    meeting: 'TS3004a',
    corpus: 'AMI Meeting Corpus (CC BY 4.0)',
    annotations: 'QMSum (MIT), Yale-LILY',
    speakers: ['Project Manager', 'Marketing'],
    general_summary: 'The team discussed price and timing.',
    specific_queries: [
      {
        query: 'What was the price?',
        answer: 'Twenty five Euros.',
        relevant_text_span: [['1', '1']],
      },
    ],
    topics: [
      {
        topic: 'Price and timing',
        relevant_text_span: [['0', '2']],
      },
    ],
  });
});

test('rejects malformed QMSum inputs instead of writing plausible empty truth', () => {
  assert.throws(() => buildReference({}), /meeting_transcripts/);
  assert.throws(() => buildTruth({ meeting_transcripts: [] }, 'TS3004a'), /general_query_list/);
});
