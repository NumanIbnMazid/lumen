import { parseTimestampCitations } from './summaryTimestampCitations.js';

export type EvaluationExpectationKind = 'fact' | 'decision' | 'action' | 'risk';

export interface EvaluationEvidenceRange {
  startMs: number;
  endMs: number;
}

export interface EvaluationTranscriptLine {
  startMs: number;
  endMs: number;
  speaker: string;
  text: string;
}

export interface RecapExpectation {
  id: string;
  kind: EvaluationExpectationKind;
  required: boolean;
  /** Alternative phrases that independently prove the expected idea was covered. */
  matchAny: string[];
  evidence: EvaluationEvidenceRange[];
  owner?: string;
  due?: string;
}

export interface AssistantQuestionExpectation {
  id: string;
  question: string;
  answerable: boolean;
  matchAny: string[];
  evidence: EvaluationEvidenceRange[];
  forbiddenClaims?: string[];
}

export interface MeetingIntelligenceFixture {
  id: string;
  title: string;
  language: string;
  templateId: string;
  transcript: EvaluationTranscriptLine[];
  recapExpectations: RecapExpectation[];
  forbiddenClaims: string[];
  requiredSectionTitles: string[];
  assistantQuestions: AssistantQuestionExpectation[];
}

export interface RecapCandidate {
  title: string;
  sections: Array<{ title: string; content: string }>;
  actionItems: string[];
  keyTimestamps: Array<{ label: string; timeS: number }>;
}

export interface RecapEvaluationDimensions {
  factualCoverage: number;
  decisionCoverage: number;
  actionCoverage: number;
  actionPrecision: number;
  riskCoverage: number;
  attributionAccuracy: number;
  evidenceQuality: number;
  groundedness: number;
  structure: number;
}

export interface MeetingIntelligenceEvaluation {
  overall: number;
  dimensions: RecapEvaluationDimensions;
  findings: string[];
}

export interface EvaluationReleaseGate {
  passed: boolean;
  failures: string[];
}

export interface AssistantCandidateAnswer {
  questionId: string;
  answer: string;
}

export interface AssistantEvaluationDimensions {
  answerCoverage: number;
  evidenceQuality: number;
  groundedness: number;
  abstentionAccuracy: number;
}

export type AssistantQuestionOutcomeStatus =
  | 'correct_supported'
  | 'correct_abstention'
  | 'false_abstention'
  | 'verification_failed'
  | 'missing_response'
  | 'incorrect_answer';

export interface AssistantQuestionOutcome {
  questionId: string;
  status: AssistantQuestionOutcomeStatus;
}

export interface AssistantEvaluation {
  overall: number;
  dimensions: AssistantEvaluationDimensions;
  findings: string[];
  questionOutcomes: AssistantQuestionOutcome[];
}

type CandidateLine = { raw: string; normalized: string };

function normalize(value: string): string {
  return value
    .normalize('NFKC')
    .toLocaleLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, ' ')
    .trim();
}

function candidateLines(candidate: RecapCandidate): CandidateLine[] {
  const timestampLabel = (timeS: number): string => {
    const seconds = Math.max(0, Math.floor(timeS));
    const minutes = Math.floor(seconds / 60);
    const remainder = seconds % 60;
    return `${String(minutes).padStart(2, '0')}:${String(remainder).padStart(2, '0')}`;
  };
  const prose = [
    candidate.title,
    ...candidate.sections.flatMap((section) => [section.title, ...section.content.split('\n')]),
    ...candidate.actionItems,
    ...candidate.keyTimestamps.map(
      (timestamp) => `${timestamp.label} [${timestampLabel(timestamp.timeS)}]`
    ),
  ];
  return prose
    .map((raw) => ({ raw, normalized: normalize(raw) }))
    .filter((line) => line.normalized.length > 0);
}

function matchingLines(expectation: RecapExpectation, lines: CandidateLine[]): CandidateLine[] {
  const phrases = expectation.matchAny.map(normalize).filter(Boolean);
  return lines.filter((line) => phrases.some((phrase) => line.normalized.includes(phrase)));
}

function percentage(numerator: number, denominator: number): number {
  if (denominator === 0) return 100;
  return Math.round((numerator / denominator) * 100);
}

function coverageForKind(
  expectations: RecapExpectation[],
  lines: CandidateLine[],
  kind?: EvaluationExpectationKind
): number {
  const relevant = expectations.filter(
    (item) => item.required && (kind ? item.kind === kind : true)
  );
  const covered = relevant.filter((item) => matchingLines(item, lines).length > 0).length;
  return percentage(covered, relevant.length);
}

function rangesOverlap(a: EvaluationEvidenceRange, b: EvaluationEvidenceRange): boolean {
  return a.startMs <= b.endMs && b.startMs <= a.endMs;
}

function lineHasSupportingCitation(line: string, expectation: RecapExpectation): boolean {
  return parseTimestampCitations(line).some((citation) =>
    citation.ranges.some((range) => {
      const cited = { startMs: range.startMs, endMs: range.endMs ?? range.startMs };
      return expectation.evidence.some((expected) => rangesOverlap(cited, expected));
    })
  );
}

function attributionScore(expectations: RecapExpectation[], lines: CandidateLine[]): number {
  const attributed = expectations.filter((item) => item.required && (item.owner || item.due));
  const correct = attributed.filter((item) => {
    const mentions = matchingLines(item, lines);
    return mentions.some((line) => {
      const ownerOk = item.owner ? line.normalized.includes(normalize(item.owner)) : true;
      const dueOk = item.due ? line.normalized.includes(normalize(item.due)) : true;
      return ownerOk && dueOk;
    });
  }).length;
  return percentage(correct, attributed.length);
}

function evidenceScore(expectations: RecapExpectation[], lines: CandidateLine[]): number {
  const required = expectations.filter((item) => item.required);
  const supported = required.filter((item) =>
    matchingLines(item, lines).some((line) => lineHasSupportingCitation(line.raw, item))
  ).length;
  return percentage(supported, required.length);
}

function keyTimestampsAreValid(
  fixture: MeetingIntelligenceFixture,
  candidate: RecapCandidate
): boolean {
  const sourceMaxS = Math.max(
    0,
    ...fixture.transcript.map((line) => Math.ceil(Math.max(line.startMs, line.endMs) / 1_000))
  );
  return candidate.keyTimestamps.every(
    (timestamp) =>
      timestamp.label.trim().length > 0 &&
      Number.isFinite(timestamp.timeS) &&
      timestamp.timeS >= 0 &&
      timestamp.timeS <= sourceMaxS
  );
}

function actionPrecisionScore(expectations: RecapExpectation[], candidate: RecapCandidate): number {
  const candidateActions = candidate.actionItems
    .map((raw) => ({ raw, normalized: normalize(raw) }))
    .filter((line) => line.normalized.length > 0);
  if (candidateActions.length === 0) return 100;
  const expectedActions = expectations.filter((expectation) => expectation.kind === 'action');
  const supported = candidateActions.filter((line) =>
    expectedActions.some((expectation) => {
      const matches = expectation.matchAny
        .map(normalize)
        .filter(Boolean)
        .some((phrase) => line.normalized.includes(phrase));
      return matches && lineHasSupportingCitation(line.raw, expectation);
    })
  ).length;
  return percentage(supported, candidateActions.length);
}

function groundednessScore(forbiddenClaims: string[], lines: CandidateLine[]): number {
  const document = lines.map((line) => line.normalized).join(' ');
  const violations = forbiddenClaims.map(normalize).filter((claim) => document.includes(claim));
  return Math.max(0, 100 - violations.length * 25);
}

function structureScore(requiredTitles: string[], candidate: RecapCandidate): number {
  if (requiredTitles.length === 0) return 100;
  const actual = candidate.sections.map((section) => normalize(section.title));
  const expected = requiredTitles.map(normalize);
  const correctPositions = expected.filter((title, index) => actual[index] === title).length;
  const titleScore = percentage(correctPositions, expected.length);
  return actual.length === expected.length ? titleScore : Math.min(titleScore, 90);
}

export function evaluateRecapCandidate(
  fixture: MeetingIntelligenceFixture,
  candidate: RecapCandidate
): MeetingIntelligenceEvaluation {
  const lines = candidateLines(candidate);
  const keyTimestampsValid = keyTimestampsAreValid(fixture, candidate);
  const dimensions: RecapEvaluationDimensions = {
    factualCoverage: coverageForKind(fixture.recapExpectations, lines),
    decisionCoverage: coverageForKind(fixture.recapExpectations, lines, 'decision'),
    actionCoverage: coverageForKind(fixture.recapExpectations, lines, 'action'),
    actionPrecision: actionPrecisionScore(fixture.recapExpectations, candidate),
    riskCoverage: coverageForKind(fixture.recapExpectations, lines, 'risk'),
    attributionAccuracy: attributionScore(fixture.recapExpectations, lines),
    evidenceQuality: keyTimestampsValid ? evidenceScore(fixture.recapExpectations, lines) : 0,
    groundedness: groundednessScore(fixture.forbiddenClaims, lines),
    structure: structureScore(fixture.requiredSectionTitles, candidate),
  };

  const findings: string[] = [];
  for (const expectation of fixture.recapExpectations.filter((item) => item.required)) {
    const mentions = matchingLines(expectation, lines);
    if (mentions.length === 0) {
      findings.push(`Missing ${expectation.kind}: ${expectation.id}`);
    } else if (!mentions.some((line) => lineHasSupportingCitation(line.raw, expectation))) {
      findings.push(`Missing or incorrect evidence citation: ${expectation.id}`);
    }
  }
  if (dimensions.attributionAccuracy < 100)
    findings.push('An action owner or due date is missing.');
  if (!keyTimestampsValid)
    findings.push('A key timestamp is empty, non-numeric, or outside the captured meeting.');
  if (dimensions.actionPrecision < 100) findings.push('The recap contains an unsupported action.');
  if (dimensions.groundedness < 100)
    findings.push('The recap contains a forbidden or contradicted claim.');
  if (dimensions.structure < 100) findings.push('Required sections are missing or out of order.');

  const values = Object.values(dimensions);
  const overall = Math.round(values.reduce((sum, score) => sum + score, 0) / values.length);
  return { overall, dimensions, findings };
}

/** Severity gates intentionally override a healthy-looking average. */
export function recapReleaseGate(evaluation: MeetingIntelligenceEvaluation): EvaluationReleaseGate {
  const failures: string[] = [];
  if (evaluation.dimensions.groundedness < 100) {
    failures.push('A forbidden or contradicted claim was emitted.');
  }
  if (evaluation.dimensions.attributionAccuracy < 100) {
    failures.push('An action owner or deadline is missing or incorrect.');
  }
  if (evaluation.dimensions.evidenceQuality < 100) {
    failures.push('Consequential claims are missing valid evidence.');
  }
  if (evaluation.dimensions.factualCoverage < 90) {
    failures.push('Labelled fact coverage is below the 90% release threshold.');
  }
  if (evaluation.dimensions.decisionCoverage < 90) {
    failures.push('Decision coverage is below the 90% release threshold.');
  }
  if (evaluation.dimensions.actionCoverage < 90) {
    failures.push('Action coverage is below the 90% release threshold.');
  }
  if (evaluation.dimensions.actionPrecision < 100) {
    failures.push('One or more action items are unsupported by an explicit commitment.');
  }
  if (evaluation.dimensions.structure < 100) {
    failures.push('The output does not conform to the selected template contract.');
  }
  return { passed: failures.length === 0, failures };
}

const ABSTENTION_PHRASES = [
  'not found',
  'not specify',
  'not mentioned',
  'not in the transcript',
  'cannot determine',
  'no evidence',
];

const ASSISTANT_VERIFICATION_FAILURE_PREFIX =
  "I couldn't verify that answer against this meeting's transcript";

function isAssistantAbstention(answer: string): boolean {
  const normalizedAnswer = normalize(answer);
  return ABSTENTION_PHRASES.some((phrase) => normalizedAnswer.includes(normalize(phrase)));
}

function assistantQuestionOutcome(
  question: AssistantQuestionExpectation,
  answer: string | undefined
): AssistantQuestionOutcome {
  const value = answer?.trim() ?? '';
  if (!value) return { questionId: question.id, status: 'missing_response' };
  if (value.startsWith(ASSISTANT_VERIFICATION_FAILURE_PREFIX)) {
    return { questionId: question.id, status: 'verification_failed' };
  }
  if (question.answerable && isAssistantAbstention(value)) {
    return { questionId: question.id, status: 'false_abstention' };
  }
  if (!question.answerable && isAssistantAbstention(value)) {
    return { questionId: question.id, status: 'correct_abstention' };
  }
  const normalizedAnswer = normalize(value);
  const hasExpectedContent = question.matchAny
    .map(normalize)
    .some((phrase) => normalizedAnswer.includes(phrase));
  if (
    question.answerable &&
    hasExpectedContent &&
    assistantAnswerSupportsEvidence(value, question)
  ) {
    return { questionId: question.id, status: 'correct_supported' };
  }
  return { questionId: question.id, status: 'incorrect_answer' };
}

function assistantAnswerSupportsEvidence(
  answer: string,
  expectation: AssistantQuestionExpectation
): boolean {
  return parseTimestampCitations(answer).some((citation) =>
    citation.ranges.some((range) => {
      const cited = { startMs: range.startMs, endMs: range.endMs ?? range.startMs };
      return expectation.evidence.some((expected) => rangesOverlap(cited, expected));
    })
  );
}

export function evaluateAssistantCandidate(
  fixture: MeetingIntelligenceFixture,
  candidate: AssistantCandidateAnswer[]
): AssistantEvaluation {
  const answerByQuestion = new Map(candidate.map((item) => [item.questionId, item.answer]));
  const answerable = fixture.assistantQuestions.filter((question) => question.answerable);
  const unanswerable = fixture.assistantQuestions.filter((question) => !question.answerable);

  const covered = answerable.filter((question) => {
    const normalizedAnswer = normalize(answerByQuestion.get(question.id) ?? '');
    return question.matchAny.map(normalize).some((phrase) => normalizedAnswer.includes(phrase));
  });
  const cited = answerable.filter((question) => {
    const answer = answerByQuestion.get(question.id) ?? '';
    return assistantAnswerSupportsEvidence(answer, question);
  });
  const abstained = unanswerable.filter((question) => {
    return isAssistantAbstention(answerByQuestion.get(question.id) ?? '');
  });
  const questionOutcomes = fixture.assistantQuestions.map((question) =>
    assistantQuestionOutcome(question, answerByQuestion.get(question.id))
  );

  const forbidden = [
    ...fixture.forbiddenClaims,
    ...fixture.assistantQuestions.flatMap((question) => question.forbiddenClaims ?? []),
  ];
  const allAnswerLines = candidate.map((item) => ({
    raw: item.answer,
    normalized: normalize(item.answer),
  }));

  const dimensions: AssistantEvaluationDimensions = {
    answerCoverage: percentage(covered.length, answerable.length),
    evidenceQuality: percentage(cited.length, answerable.length),
    groundedness: groundednessScore(forbidden, allAnswerLines),
    abstentionAccuracy: percentage(abstained.length, unanswerable.length),
  };
  const findings: string[] = [];
  for (const question of answerable) {
    const answer = answerByQuestion.get(question.id) ?? '';
    const outcome = questionOutcomes.find((item) => item.questionId === question.id)?.status;
    if (outcome === 'missing_response') {
      findings.push(`Missing assistant response: ${question.id}`);
      continue;
    }
    if (outcome === 'verification_failed') {
      findings.push(`Assistant verifier rejected an answer: ${question.id}`);
      continue;
    }
    if (outcome === 'false_abstention') {
      findings.push(`False abstention for answerable question: ${question.id}`);
      continue;
    }
    const normalizedAnswer = normalize(answer);
    if (!question.matchAny.map(normalize).some((phrase) => normalizedAnswer.includes(phrase))) {
      findings.push(`Incomplete assistant answer: ${question.id}`);
    } else if (!assistantAnswerSupportsEvidence(answer, question)) {
      findings.push(`Missing or incorrect assistant citation: ${question.id}`);
    }
  }
  for (const question of unanswerable) {
    const outcome = questionOutcomes.find((item) => item.questionId === question.id)?.status;
    if (outcome === 'missing_response') {
      findings.push(`Missing assistant response: ${question.id}`);
    } else if (outcome === 'verification_failed') {
      findings.push(`Assistant verifier rejected an answer: ${question.id}`);
    } else if (outcome !== 'correct_abstention') {
      findings.push(`Assistant should abstain: ${question.id}`);
    }
  }
  if (dimensions.groundedness < 100)
    findings.push('An assistant answer contains a forbidden claim.');

  const values = Object.values(dimensions);
  const overall = Math.round(values.reduce((sum, score) => sum + score, 0) / values.length);
  return { overall, dimensions, findings, questionOutcomes };
}

/** Assistant answers ship only when every critical grounding dimension passes. */
export function assistantReleaseGate(evaluation: AssistantEvaluation): EvaluationReleaseGate {
  const failures: string[] = [];
  if (evaluation.dimensions.groundedness < 100) {
    failures.push('An Assistant answer contains a forbidden or contradicted claim.');
  }
  if (evaluation.dimensions.evidenceQuality < 100) {
    failures.push('An answerable Assistant response is missing valid transcript evidence.');
  }
  if (evaluation.dimensions.answerCoverage < 90) {
    failures.push('Assistant answer coverage is below the 90% release threshold.');
  }
  if (evaluation.dimensions.abstentionAccuracy < 100) {
    failures.push('Assistant failed to abstain when the meeting could not answer.');
  }
  return { passed: failures.length === 0, failures };
}
