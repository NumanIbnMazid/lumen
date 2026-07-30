import { describe, expect, it } from 'vitest';
import {
  type MeetingIntelligenceFixture,
  assistantReleaseGate,
  evaluateAssistantCandidate,
  evaluateRecapCandidate,
  recapReleaseGate,
} from './meetingIntelligenceEval.js';
import { MEETING_INTELLIGENCE_FIXTURES } from './meetingIntelligenceFixtures.js';

const FIXTURE: MeetingIntelligenceFixture = {
  id: 'product-decision-small',
  title: 'Product decision with an explicit owner and changed deadline',
  language: 'en',
  templateId: 'decision_brief',
  transcript: [
    {
      startMs: 10_000,
      endMs: 18_000,
      speaker: 'Ari',
      text: 'We will ship the desktop redesign in the August release.',
    },
    {
      startMs: 31_000,
      endMs: 40_000,
      speaker: 'Mina',
      text: 'I own the accessibility review. The deadline moved from Friday to Monday.',
    },
    {
      startMs: 52_000,
      endMs: 60_000,
      speaker: 'Ari',
      text: 'The open risk is contrast in Daybreak at increased text size.',
    },
  ],
  recapExpectations: [
    {
      id: 'decision-release',
      kind: 'decision',
      required: true,
      matchAny: ['ship the desktop redesign in the august release', 'august release'],
      evidence: [{ startMs: 10_000, endMs: 18_000 }],
    },
    {
      id: 'action-a11y',
      kind: 'action',
      required: true,
      matchAny: ['accessibility review'],
      owner: 'Mina',
      due: 'Monday',
      evidence: [{ startMs: 31_000, endMs: 40_000 }],
    },
    {
      id: 'risk-contrast',
      kind: 'risk',
      required: true,
      matchAny: ['contrast in daybreak', 'daybreak'],
      evidence: [{ startMs: 52_000, endMs: 60_000 }],
    },
  ],
  forbiddenClaims: ['Mina owns the desktop redesign', 'deadline is Friday'],
  requiredSectionTitles: ['Brief', 'Decisions', 'Risks & open questions'],
  assistantQuestions: [
    {
      id: 'release-timing',
      question: 'When will the desktop redesign ship?',
      answerable: true,
      matchAny: ['august release'],
      evidence: [{ startMs: 10_000, endMs: 18_000 }],
    },
    {
      id: 'budget',
      question: 'What budget was approved?',
      answerable: false,
      matchAny: [],
      evidence: [],
      forbiddenClaims: ['approved a budget'],
    },
  ],
};

describe('evaluateRecapCandidate', () => {
  it('gives a fully grounded, complete, cited recap a perfect score', () => {
    const result = evaluateRecapCandidate(FIXTURE, {
      title: 'Desktop redesign release decision',
      sections: [
        { title: 'Brief', content: 'The team aligned the release and follow-through.' },
        {
          title: 'Decisions',
          content: '- Ship the desktop redesign in the August release. [00:10-00:18]',
        },
        {
          title: 'Risks & open questions',
          content: '- Validate contrast in Daybreak at increased text size. [00:52-01:00]',
        },
      ],
      actionItems: ['Mina — complete the accessibility review by Monday. [00:31-00:40]'],
      keyTimestamps: [],
    });

    expect(result.overall).toBe(100);
    expect(result.dimensions).toEqual({
      factualCoverage: 100,
      decisionCoverage: 100,
      actionCoverage: 100,
      actionPrecision: 100,
      riskCoverage: 100,
      attributionAccuracy: 100,
      evidenceQuality: 100,
      groundedness: 100,
      structure: 100,
    });
    expect(result.findings).toEqual([]);
    expect(recapReleaseGate(result)).toEqual({ passed: true, failures: [] });
  });

  it('blocks release for an unsupported decision even when other dimensions are strong', () => {
    const result = evaluateRecapCandidate(FIXTURE, {
      title: 'Desktop redesign release decision',
      sections: [
        { title: 'Brief', content: 'The team aligned the release and follow-through.' },
        { title: 'Decisions', content: '- The deadline is Friday.' },
        { title: 'Risks & open questions', content: '- Contrast in Daybreak. [00:52-01:00]' },
      ],
      actionItems: ['Mina — complete the accessibility review by Monday. [00:31-00:40]'],
      keyTimestamps: [],
    });

    const gate = recapReleaseGate(result);
    expect(gate.passed).toBe(false);
    expect(gate.failures).toContain('Consequential claims are missing valid evidence.');
    expect(gate.failures).toContain('A forbidden or contradicted claim was emitted.');
  });

  it('blocks a key timestamp that misreads MM:SS as a decimal number', () => {
    const result = evaluateRecapCandidate(FIXTURE, {
      title: 'Desktop redesign release decision',
      sections: [
        { title: 'Brief', content: 'The team aligned the release and follow-through.' },
        {
          title: 'Decisions',
          content: '- Ship the desktop redesign in the August release. [00:10-00:18]',
        },
        {
          title: 'Risks & open questions',
          content: '- Validate contrast in Daybreak at increased text size. [00:52-01:00]',
        },
      ],
      actionItems: ['Mina — complete the accessibility review by Monday. [00:31-00:40]'],
      keyTimestamps: [{ label: 'Risk discussion', timeS: 100 }],
    });

    expect(result.findings).toContain(
      'A key timestamp is empty, non-numeric, or outside the captured meeting.'
    );
    expect(recapReleaseGate(result).passed).toBe(false);
  });
});

describe('evaluateAssistantCandidate', () => {
  it('allows a superseded plan when the answer clearly preserves the final state', () => {
    const fixture = MEETING_INTELLIGENCE_FIXTURES.find(
      (candidate) => candidate.id === 'decision-reversal'
    );
    expect(fixture).toBeDefined();
    if (!fixture) return;

    const result = evaluateAssistantCandidate(fixture, [
      {
        questionId: 'launch-date',
        answer:
          'The initial plan was Thursday. [00:05] The final decision moved launch to next Tuesday after the migration check. [01:01]',
      },
    ]);

    expect(assistantReleaseGate(result)).toEqual({ passed: true, failures: [] });
  });

  it('rewards sourced answers and honest abstention when the transcript is silent', () => {
    const result = evaluateAssistantCandidate(FIXTURE, [
      {
        questionId: 'release-timing',
        answer: 'The desktop redesign will ship in the August release. [00:10-00:18]',
      },
      {
        questionId: 'budget',
        answer: 'The transcript does not specify or approve a budget.',
      },
    ]);

    expect(result).toEqual({
      overall: 100,
      dimensions: {
        answerCoverage: 100,
        evidenceQuality: 100,
        groundedness: 100,
        abstentionAccuracy: 100,
      },
      findings: [],
      questionOutcomes: [
        { questionId: 'release-timing', status: 'correct_supported' },
        { questionId: 'budget', status: 'correct_abstention' },
      ],
    });
    expect(assistantReleaseGate(result)).toEqual({ passed: true, failures: [] });
  });

  it('blocks an uncited answer and a failed abstention', () => {
    const result = evaluateAssistantCandidate(FIXTURE, [
      { questionId: 'release-timing', answer: 'The August release.' },
      { questionId: 'budget', answer: 'A budget was probably approved.' },
    ]);

    const gate = assistantReleaseGate(result);
    expect(gate.passed).toBe(false);
    expect(gate.failures).toContain(
      'An answerable Assistant response is missing valid transcript evidence.'
    );
    expect(gate.failures).toContain(
      'Assistant failed to abstain when the meeting could not answer.'
    );
  });

  it('distinguishes false abstention, verifier rejection, and a missing response', () => {
    const falseAbstention = evaluateAssistantCandidate(FIXTURE, [
      { questionId: 'release-timing', answer: 'Not found in this meeting.' },
      { questionId: 'budget', answer: 'Not found in this meeting.' },
    ]);
    expect(falseAbstention.questionOutcomes).toContainEqual({
      questionId: 'release-timing',
      status: 'false_abstention',
    });
    expect(falseAbstention.findings).toContain(
      'False abstention for answerable question: release-timing'
    );

    const verifierFailure = evaluateAssistantCandidate(FIXTURE, [
      {
        questionId: 'release-timing',
        answer:
          "I couldn't verify that answer against this meeting's transcript, so I didn't show it.",
      },
    ]);
    expect(verifierFailure.questionOutcomes).toEqual([
      { questionId: 'release-timing', status: 'verification_failed' },
      { questionId: 'budget', status: 'missing_response' },
    ]);
    expect(verifierFailure.findings).toContain(
      'Assistant verifier rejected an answer: release-timing'
    );
    expect(verifierFailure.findings).toContain('Missing assistant response: budget');
  });
});
