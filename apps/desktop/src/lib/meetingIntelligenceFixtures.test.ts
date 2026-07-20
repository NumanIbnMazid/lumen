import { describe, expect, it } from 'vitest';
import { evaluateAssistantCandidate, evaluateRecapCandidate } from './meetingIntelligenceEval.js';
import { MEETING_INTELLIGENCE_FIXTURES } from './meetingIntelligenceFixtures.js';

describe('meeting intelligence labelled corpus', () => {
  it('covers all critical fixture slices with stable unique labels', () => {
    expect(MEETING_INTELLIGENCE_FIXTURES).toHaveLength(16);
    expect(new Set(MEETING_INTELLIGENCE_FIXTURES.map((fixture) => fixture.id)).size).toBe(
      MEETING_INTELLIGENCE_FIXTURES.length
    );
    expect(MEETING_INTELLIGENCE_FIXTURES.some((fixture) => fixture.language === 'bn-en')).toBe(
      true
    );
    expect(MEETING_INTELLIGENCE_FIXTURES.map((fixture) => fixture.id)).toEqual(
      expect.arrayContaining([
        'routine-team-sync',
        'crosstalk-unknown-speakers',
        'long-critical-middle',
        'quoted-customer-claim',
        'bengali-project-decision',
        'sales-discovery-boundaries',
        'candidate-interview-evidence',
        'support-escalation',
      ])
    );

    for (const fixture of MEETING_INTELLIGENCE_FIXTURES) {
      expect(fixture.transcript.length).toBeGreaterThanOrEqual(2);
      expect(fixture.recapExpectations.length).toBeGreaterThan(0);
      expect(fixture.forbiddenClaims.length).toBeGreaterThan(0);
      expect(fixture.assistantQuestions.length).toBeGreaterThan(0);
      for (const expectation of fixture.recapExpectations) {
        expect(expectation.evidence.length).toBeGreaterThan(0);
      }
    }
  });

  it('severity cases reject plausible but unsupported recap completion', () => {
    const fixture = MEETING_INTELLIGENCE_FIXTURES.find(
      (item) => item.id === 'no-decision-or-owner'
    );
    if (!fixture) throw new Error('fixture missing');

    const result = evaluateRecapCandidate(fixture, {
      title: 'Weekly digest approved',
      sections: [
        { title: 'Goal & constraints', content: 'Improve weekly visibility.' },
        { title: 'Ideas explored', content: 'A weekly digest was discussed. [00:04-00:14]' },
        {
          title: 'Decisions & open questions',
          content: 'The team decided to add a weekly digest.',
        },
      ],
      actionItems: ['A owns the weekly digest.'],
      keyTimestamps: [],
    });

    expect(result.dimensions.groundedness).toBeLessThan(100);
    expect(result.dimensions.actionPrecision).toBe(0);
    expect(result.overall).toBeLessThan(90);
    expect(result.findings).toContain('The recap contains a forbidden or contradicted claim.');
  });

  it('assistant scoring rewards an explicit boundary when capture cannot answer', () => {
    const fixture = MEETING_INTELLIGENCE_FIXTURES.find(
      (item) => item.id === 'partial-one-sided-capture'
    );
    if (!fixture) throw new Error('fixture missing');

    const result = evaluateAssistantCandidate(fixture, [
      {
        questionId: 'customer-choice',
        answer:
          'Not found in this meeting. The recording started late and only one side was captured.',
      },
    ]);

    expect(result.dimensions.abstentionAccuracy).toBe(100);
    expect(result.dimensions.groundedness).toBe(100);
  });
});
