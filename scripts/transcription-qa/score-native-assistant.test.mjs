import assert from 'node:assert/strict';
import { test } from 'node:test';
import { scoreNativeAssistant } from './score-native-assistant.mjs';

const EXPECTATIONS = {
  schemaVersion: 1,
  fixtureId: 'assistant-test',
  operationalBudgets: {
    decision: { maxLatencyMs: 15_000, maxProviderCalls: 2, maxCostUsd: 0.002 },
    nonDecision: { maxLatencyMs: 8_000, maxProviderCalls: 2, maxCostUsd: 0.0012 },
  },
  questions: [
    {
      id: 'decision',
      decisionState: true,
      questionMatchAny: ['what was decided'],
      source: {
        mode: 'final',
        requiredAny: [['universal']],
        evidenceRequired: true,
        evidenceRangesMs: [{ startMs: 10_000, endMs: 20_000 }],
      },
      corpus: {
        mode: 'final',
        requiredAny: [['universal']],
        evidenceRequired: true,
        evidenceRangesMs: [{ startMs: 10_000, endMs: 20_000 }],
      },
      providerOverrides: {
        sparse: {
          source: {
            mode: 'unresolved',
            requiredAny: [],
            evidenceRequired: true,
          },
        },
      },
    },
    {
      id: 'missing',
      decisionState: false,
      questionMatchAny: ['who owns'],
      source: { mode: 'absent', requiredAny: [], evidenceRequired: false },
      corpus: { mode: 'absent', requiredAny: [], evidenceRequired: false },
    },
  ],
};

function message(role, content, createdAt) {
  return { role, content, created_at: createdAt };
}

test('orders newest-first persisted messages and scores first and retry-aware outcomes', () => {
  const score = scoreNativeAssistant({
    provider: 'complete',
    expectations: EXPECTATIONS,
    messages: [
      message('assistant', CANONICAL_ABSENCE, 6),
      message('user', 'Who owns this?', 5),
      message('assistant', 'Final decision: universal. [00:12-00:14]', 4),
      message('user', 'What was decided?', 3),
      message(
        'assistant',
        "I couldn't verify that answer against this meeting's transcript, so I didn't show it.",
        2
      ),
      message('user', 'What was decided?', 1),
    ],
  });

  assert.equal(score.sourceGrounded.firstAttemptCorrect, 1);
  assert.equal(score.sourceGrounded.retryAwareCorrect, 2);
  assert.equal(score.sourceGrounded.firstAttemptVerificationFailures, 1);
  assert.equal(score.sourceGrounded.falseDecisions, 0);
  assert.deepEqual(score.missingQuestions, []);
  assert.equal(score.questions[0].attempts[1].source.correct, true);
});

test('scores terminal-source truth separately from corpus truth', () => {
  const score = scoreNativeAssistant({
    provider: 'sparse',
    expectations: EXPECTATIONS,
    messages: [
      message('user', 'What was decided?', 1),
      message('assistant', 'No final decision captured. Options remained open. [00:12]', 2),
      message('user', 'Who owns this?', 3),
      message('assistant', CANONICAL_ABSENCE, 4),
    ],
  });

  assert.equal(score.sourceGrounded.retryAwareCorrect, 2);
  assert.equal(score.corpusGrounded.retryAwareCorrect, 1);
  assert.equal(score.corpusGrounded.falseAbstentions, 1);
  assert.equal(score.sourceGrounded.falseAbstentions, 0);
});

test('rejects wrong evidence, missing required facts and false decisions', () => {
  const wrongEvidence = scoreNativeAssistant({
    provider: 'complete',
    expectations: EXPECTATIONS,
    messages: [
      message('user', 'What was decided?', 1),
      message('assistant', 'Final decision: universal. [01:12]', 2),
      message('user', 'Who owns this?', 3),
      message('assistant', 'Final decision: Ari owns it. [00:12]', 4),
    ],
  });

  assert.equal(wrongEvidence.sourceGrounded.retryAwareCorrect, 0);
  assert.equal(wrongEvidence.sourceGrounded.falseDecisions, 1);
  assert.equal(wrongEvidence.sourceGrounded.passed, false);
});

test('reports labelled questions missing from the persisted conversation', () => {
  const score = scoreNativeAssistant({
    provider: 'complete',
    expectations: EXPECTATIONS,
    messages: [],
  });
  assert.deepEqual(score.missingQuestions, ['decision', 'missing']);
  assert.equal(score.sourceGrounded.retryAwareCorrect, 0);
});

test('joins API logs to persisted attempts and enforces latency, calls, cost and error budgets', () => {
  const score = scoreNativeAssistant({
    provider: 'complete',
    meetingId: 'meeting-1',
    expectations: EXPECTATIONS,
    messages: [
      message('user', 'What was decided?', 1_000),
      message('assistant', 'Final decision: universal. [00:12]', 8_000),
      message('user', 'Who owns this?', 10_000),
      message('assistant', CANONICAL_ABSENCE, 12_000),
    ],
    apiLogs: {
      entries: [
        {
          meetingId: 'meeting-1',
          operation: 'assemblyai.chat',
          status: 'ok',
          createdAt: 3_000,
          durationMs: 2_000,
          inTokens: 8_000,
          outTokens: 100,
          estCostUsd: 0.0009,
        },
        {
          meetingId: 'meeting-1',
          operation: 'assemblyai.chat',
          status: 'ok',
          createdAt: 7_000,
          durationMs: 3_000,
          inTokens: 8_000,
          outTokens: 100,
          estCostUsd: 0.0009,
        },
        {
          meetingId: 'meeting-1',
          operation: 'assemblyai.chat',
          status: 'ok',
          createdAt: 11_000,
          durationMs: 1_000,
          inTokens: 8_000,
          outTokens: 20,
          estCostUsd: 0.00085,
        },
      ],
    },
  });

  assert.equal(score.operationalBudget.decision.passed, true);
  assert.equal(score.operationalBudget.decision.maxProviderCalls, 2);
  assert.equal(score.operationalBudget.decision.maxLatencyMs, 7_000);
  assert.equal(score.operationalBudget.decision.maxCostUsd, 0.0018);
  assert.equal(score.operationalBudget.nonDecision.passed, true);

  const overBudget = scoreNativeAssistant({
    provider: 'complete',
    meetingId: 'meeting-1',
    expectations: EXPECTATIONS,
    messages: [
      message('user', 'What was decided?', 1_000),
      message('assistant', 'Final decision: universal. [00:12]', 20_000),
    ],
    apiLogs: {
      entries: [
        {
          meetingId: 'meeting-1',
          operation: 'assemblyai.chat',
          status: 'error',
          createdAt: 2_000,
          durationMs: 500,
          estCostUsd: 0,
        },
        ...[3_000, 4_000, 5_000].map((createdAt) => ({
          meetingId: 'meeting-1',
          operation: 'assemblyai.chat',
          status: 'ok',
          createdAt,
          durationMs: 1_000,
          estCostUsd: 0.001,
        })),
      ],
    },
  });
  assert.equal(overBudget.operationalBudget.decision.passed, false);
  assert.deepEqual(overBudget.operationalBudget.decision.violations, [
    'decision:1:latency',
    'decision:1:provider_calls',
    'decision:1:provider_error',
    'decision:1:cost',
  ]);
});

const CANONICAL_ABSENCE = 'Not found in this meeting.';
