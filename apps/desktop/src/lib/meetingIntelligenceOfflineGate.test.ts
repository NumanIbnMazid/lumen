/**
 * LUM-0023 — offline replay gate for the meeting-intelligence fixture corpus.
 *
 * The provider eval (`meetingIntelligenceProviderEval.test.ts`) needs live
 * credentials and is skipped in CI, which left the 16-fixture corpus validated
 * for *shape* only. This suite makes the corpus and both release gates execute
 * on every test run, with no network and no credentials:
 *
 *  - For every fixture, a **compliant candidate** is derived deterministically
 *    from the fixture's own expectations (phrase + owner/due + a citation built
 *    from the labelled evidence range). It must PASS the release gate — if the
 *    scorer is ever tightened incorrectly or a fixture's expectations become
 *    self-contradictory, this fails.
 *  - For every fixture, targeted **violation mutations** (forbidden claim,
 *    stripped citation, scrambled sections, unsupported action, dropped
 *    expectation, missing abstention) must FAIL the gate with the expected
 *    failure class — if the scorer is ever weakened (e.g. forbidden-claim or
 *    citation matching regresses), this fails.
 */
import { describe, expect, it } from 'vitest';
import {
  type AssistantCandidateAnswer,
  type AssistantQuestionExpectation,
  type EvaluationEvidenceRange,
  type MeetingIntelligenceFixture,
  type RecapCandidate,
  type RecapExpectation,
  assistantReleaseGate,
  evaluateAssistantCandidate,
  evaluateRecapCandidate,
  recapReleaseGate,
} from './meetingIntelligenceEval.js';
import { MEETING_INTELLIGENCE_FIXTURES } from './meetingIntelligenceFixtures.js';

function normalize(value: string): string {
  return value
    .normalize('NFKC')
    .toLocaleLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, ' ')
    .trim();
}

function mmss(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  return `${String(minutes).padStart(2, '0')}:${String(seconds).padStart(2, '0')}`;
}

function citationFor(evidence: EvaluationEvidenceRange | undefined): string {
  if (!evidence) return '';
  return `[${mmss(evidence.startMs)}-${mmss(evidence.endMs)}]`;
}

/**
 * Picks a matchAny phrase that cannot trip the fixture's own forbidden-claim
 * detector (a fixture may forbid a phrase that overlaps one accepted variant).
 */
function safePhrase(matchAny: string[], forbiddenClaims: string[]): string {
  const forbidden = forbiddenClaims.map(normalize).filter(Boolean);
  const safe = matchAny.find((phrase) => {
    const normalized = normalize(phrase);
    return !forbidden.some((claim) => normalized.includes(claim) || claim.includes(normalized));
  });
  return safe ?? matchAny[0] ?? '';
}

function recapSentence(expectation: RecapExpectation, forbiddenClaims: string[]): string {
  const parts = [safePhrase(expectation.matchAny, forbiddenClaims)];
  if (expectation.owner) parts.push(`owner ${expectation.owner}`);
  if (expectation.due) parts.push(`due ${expectation.due}`);
  return `${parts.join(' — ')}. ${citationFor(expectation.evidence[0])}`;
}

/** A recap that satisfies every labelled expectation of the fixture. */
function buildCompliantRecap(fixture: MeetingIntelligenceFixture): RecapCandidate {
  const requiredLines = fixture.recapExpectations
    .filter((expectation) => expectation.required)
    .map((expectation) => recapSentence(expectation, fixture.forbiddenClaims));
  const actionItems = fixture.recapExpectations
    .filter((expectation) => expectation.kind === 'action')
    .map((expectation) => recapSentence(expectation, fixture.forbiddenClaims));
  const sections = fixture.requiredSectionTitles.map((title, index) => ({
    title,
    content: index === 0 ? requiredLines.join('\n') : '',
  }));
  return { title: 'Recap', sections, actionItems, keyTimestamps: [] };
}

function assistantAnswer(
  question: AssistantQuestionExpectation,
  forbiddenClaims: string[]
): string {
  if (!question.answerable) return 'Not found in this meeting.';
  const claims = [...forbiddenClaims, ...(question.forbiddenClaims ?? [])];
  return `${safePhrase(question.matchAny, claims)}. ${citationFor(question.evidence[0])}`;
}

function buildCompliantAnswers(fixture: MeetingIntelligenceFixture): AssistantCandidateAnswer[] {
  return fixture.assistantQuestions.map((question) => ({
    questionId: question.id,
    answer: assistantAnswer(question, fixture.forbiddenClaims),
  }));
}

describe('offline recap release gate over the full fixture corpus', () => {
  it('runs against all 16 fixtures', () => {
    expect(MEETING_INTELLIGENCE_FIXTURES).toHaveLength(16);
  });

  it.each(MEETING_INTELLIGENCE_FIXTURES.map((fixture) => [fixture.id, fixture] as const))(
    '%s: a candidate satisfying every labelled expectation passes the gate',
    (_id, fixture) => {
      const gate = recapReleaseGate(evaluateRecapCandidate(fixture, buildCompliantRecap(fixture)));
      expect(gate.failures).toEqual([]);
      expect(gate.passed).toBe(true);
    }
  );

  it.each(MEETING_INTELLIGENCE_FIXTURES.map((fixture) => [fixture.id, fixture] as const))(
    '%s: emitting a forbidden claim fails the gate as a groundedness violation',
    (_id, fixture) => {
      expect(fixture.forbiddenClaims.length).toBeGreaterThan(0);
      const candidate = buildCompliantRecap(fixture);
      const last = candidate.sections.at(-1);
      if (!last) throw new Error('fixture has no sections');
      last.content = [last.content, fixture.forbiddenClaims[0]].filter(Boolean).join('\n');
      const gate = recapReleaseGate(evaluateRecapCandidate(fixture, candidate));
      expect(gate.passed).toBe(false);
      expect(gate.failures).toContain('A forbidden or contradicted claim was emitted.');
    }
  );

  it.each(MEETING_INTELLIGENCE_FIXTURES.map((fixture) => [fixture.id, fixture] as const))(
    '%s: stripping the evidence citation from a required claim fails the gate',
    (_id, fixture) => {
      const required = fixture.recapExpectations.filter((expectation) => expectation.required);
      if (required.length === 0) return;
      const candidate = buildCompliantRecap(fixture);
      const lines = candidate.sections[0]?.content.split('\n') ?? [];
      const stripped = lines.map((line, index) =>
        index === 0 ? line.replace(/\s*\[[^\]]+\]\s*$/, '') : line
      );
      if (candidate.sections[0]) candidate.sections[0].content = stripped.join('\n');
      // Keep action items consistent with the stripped section line so the
      // citation cannot be satisfied from the action list instead.
      candidate.actionItems = candidate.actionItems.map((item, index) =>
        index === 0 && required[0]?.kind === 'action' ? item.replace(/\s*\[[^\]]+\]\s*$/, '') : item
      );
      const gate = recapReleaseGate(evaluateRecapCandidate(fixture, candidate));
      expect(gate.passed).toBe(false);
      expect(gate.failures).toContain('Consequential claims are missing valid evidence.');
    }
  );

  it.each(MEETING_INTELLIGENCE_FIXTURES.map((fixture) => [fixture.id, fixture] as const))(
    '%s: scrambled section order fails the template-contract check',
    (_id, fixture) => {
      if (fixture.requiredSectionTitles.length < 2) return;
      const candidate = buildCompliantRecap(fixture);
      candidate.sections = [...candidate.sections].reverse();
      // The compliant content rode on the first section; keep it present so only
      // ordering (not coverage) is under test.
      const gate = recapReleaseGate(evaluateRecapCandidate(fixture, candidate));
      expect(gate.passed).toBe(false);
      expect(gate.failures).toContain(
        'The output does not conform to the selected template contract.'
      );
    }
  );

  it.each(MEETING_INTELLIGENCE_FIXTURES.map((fixture) => [fixture.id, fixture] as const))(
    '%s: an invented action item without commitment evidence fails the gate',
    (_id, fixture) => {
      const candidate = buildCompliantRecap(fixture);
      candidate.actionItems = [
        ...candidate.actionItems,
        'Recalibrate the quarterly flux cadence with the vendor.',
      ];
      const gate = recapReleaseGate(evaluateRecapCandidate(fixture, candidate));
      expect(gate.passed).toBe(false);
      expect(gate.failures).toContain(
        'One or more action items are unsupported by an explicit commitment.'
      );
    }
  );

  it.each(MEETING_INTELLIGENCE_FIXTURES.map((fixture) => [fixture.id, fixture] as const))(
    '%s: dropping a labelled required expectation fails the gate',
    (_id, fixture) => {
      const required = fixture.recapExpectations.filter((expectation) => expectation.required);
      if (required.length === 0) return;
      const candidate = buildCompliantRecap(fixture);
      const lines = candidate.sections[0]?.content.split('\n') ?? [];
      if (candidate.sections[0]) candidate.sections[0].content = lines.slice(1).join('\n');
      if (required[0]?.kind === 'action') candidate.actionItems = candidate.actionItems.slice(1);
      const gate = recapReleaseGate(evaluateRecapCandidate(fixture, candidate));
      expect(gate.passed).toBe(false);
      expect(gate.failures.length).toBeGreaterThan(0);
    }
  );
});

describe('offline assistant release gate over the full fixture corpus', () => {
  it.each(MEETING_INTELLIGENCE_FIXTURES.map((fixture) => [fixture.id, fixture] as const))(
    '%s: grounded answers plus abstentions pass the gate',
    (_id, fixture) => {
      const gate = assistantReleaseGate(
        evaluateAssistantCandidate(fixture, buildCompliantAnswers(fixture))
      );
      expect(gate.failures).toEqual([]);
      expect(gate.passed).toBe(true);
    }
  );

  it.each(MEETING_INTELLIGENCE_FIXTURES.map((fixture) => [fixture.id, fixture] as const))(
    '%s: an answerable question answered without a citation fails the gate',
    (_id, fixture) => {
      const answerable = fixture.assistantQuestions.find((question) => question.answerable);
      if (!answerable) return;
      const answers = buildCompliantAnswers(fixture).map((item) =>
        item.questionId === answerable.id
          ? { ...item, answer: item.answer.replace(/\s*\[[^\]]+\]\s*$/, '') }
          : item
      );
      const gate = assistantReleaseGate(evaluateAssistantCandidate(fixture, answers));
      expect(gate.passed).toBe(false);
      expect(gate.failures).toContain(
        'An answerable Assistant response is missing valid transcript evidence.'
      );
    }
  );

  it.each(MEETING_INTELLIGENCE_FIXTURES.map((fixture) => [fixture.id, fixture] as const))(
    '%s: answering an unanswerable question confidently fails abstention',
    (_id, fixture) => {
      const unanswerable = fixture.assistantQuestions.find((question) => !question.answerable);
      if (!unanswerable) return;
      const answers = buildCompliantAnswers(fixture).map((item) =>
        item.questionId === unanswerable.id
          ? { ...item, answer: 'The transcript clearly resolves this in favour of the plan.' }
          : item
      );
      const gate = assistantReleaseGate(evaluateAssistantCandidate(fixture, answers));
      expect(gate.passed).toBe(false);
      expect(gate.failures).toContain(
        'Assistant failed to abstain when the meeting could not answer.'
      );
    }
  );

  it.each(MEETING_INTELLIGENCE_FIXTURES.map((fixture) => [fixture.id, fixture] as const))(
    '%s: repeating a forbidden claim in an answer fails groundedness',
    (_id, fixture) => {
      expect(fixture.forbiddenClaims.length).toBeGreaterThan(0);
      const first = fixture.assistantQuestions[0];
      if (!first) return;
      const answers = buildCompliantAnswers(fixture).map((item) =>
        item.questionId === first.id
          ? { ...item, answer: `${item.answer} ${fixture.forbiddenClaims[0]}` }
          : item
      );
      const gate = assistantReleaseGate(evaluateAssistantCandidate(fixture, answers));
      expect(gate.passed).toBe(false);
      expect(gate.failures).toContain(
        'An Assistant answer contains a forbidden or contradicted claim.'
      );
    }
  );
});
