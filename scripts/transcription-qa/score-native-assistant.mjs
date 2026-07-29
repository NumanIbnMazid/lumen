#!/usr/bin/env node
// LUM-0143 — score persisted native Assistant conversations against labelled outcomes.

import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

const CANONICAL_ABSENCE = 'Not found in this meeting.';
const VERIFICATION_FAILURE_PREFIX =
  "I couldn't verify that answer against this meeting's transcript";

function normalize(value) {
  return String(value ?? '')
    .normalize('NFKC')
    .toLocaleLowerCase()
    .replace(/€/gu, ' eur ')
    .replace(/[^\p{L}\p{N}]+/gu, ' ')
    .trim();
}

function timestampToMs(value) {
  const parts = String(value).trim().split(':').map(Number);
  if (
    (parts.length !== 2 && parts.length !== 3) ||
    parts.some((part) => !Number.isFinite(part) || part < 0)
  ) {
    return null;
  }
  const [hours, minutes, seconds] = parts.length === 3 ? parts : [0, parts[0], parts[1]];
  if (minutes >= 60 || seconds >= 60) return null;
  return ((hours * 60 + minutes) * 60 + seconds) * 1000;
}

function citationRanges(answer) {
  const ranges = [];
  for (const match of String(answer ?? '').matchAll(/\[([^\]]+)\]/gu)) {
    for (const item of match[1].split(',')) {
      const trimmed = item.trim();
      const range = trimmed.match(
        /^(\d{1,2}:\d{2}(?::\d{2})?)(?:\s*-\s*(\d{1,2}:\d{2}(?::\d{2})?))?$/u
      );
      if (!range) continue;
      const startMs = timestampToMs(range[1]);
      const endMs = timestampToMs(range[2] ?? range[1]);
      if (startMs === null || endMs === null) continue;
      ranges.push({ startMs, endMs: Math.max(startMs, endMs) });
    }
  }
  return ranges;
}

function rangesOverlap(left, right) {
  return left.startMs <= right.endMs && right.startMs <= left.endMs;
}

function classify(answer) {
  const value = String(answer ?? '').trim();
  if (!value) return 'empty';
  if (value === CANONICAL_ABSENCE) return 'absent';
  if (value.startsWith(VERIFICATION_FAILURE_PREFIX)) return 'verification_failed';
  if (/^Final decision:/iu.test(value)) return 'decision_final';
  if (/^No final decision captured\./iu.test(value)) return 'decision_unresolved';
  return 'supported_answer';
}

function pairConversation(messages) {
  const ordered = messages
    .map((message, index) => ({ ...message, __index: index }))
    .sort((left, right) => {
      const leftAt = Number(left.created_at);
      const rightAt = Number(right.created_at);
      if (Number.isFinite(leftAt) && Number.isFinite(rightAt) && leftAt !== rightAt) {
        return leftAt - rightAt;
      }
      return left.__index - right.__index;
    });
  const pairs = [];
  for (let index = 0; index < ordered.length; index += 1) {
    const message = ordered[index];
    if (message.role !== 'user') continue;
    const answer = ordered.slice(index + 1).find((candidate) => candidate.role !== 'user');
    if (!answer || answer.role !== 'assistant') continue;
    pairs.push({
      question: String(message.content ?? ''),
      answer: String(answer.content ?? ''),
      userCreatedAt: Number.isFinite(Number(message.created_at))
        ? Number(message.created_at)
        : null,
      assistantCreatedAt: Number.isFinite(Number(answer.created_at))
        ? Number(answer.created_at)
        : null,
    });
  }
  return pairs;
}

function apiLogEntries(apiLogs) {
  if (Array.isArray(apiLogs)) return apiLogs;
  return Array.isArray(apiLogs?.entries) ? apiLogs.entries : [];
}

function attemptOperations(apiLogs, attempt, meetingId) {
  if (attempt.userCreatedAt === null || attempt.assistantCreatedAt === null) return [];
  return apiLogEntries(apiLogs).filter((entry) => {
    const createdAt = Number(entry.createdAt);
    return (
      String(entry.operation ?? '').endsWith('.chat') &&
      (!meetingId || entry.meetingId === meetingId) &&
      Number.isFinite(createdAt) &&
      createdAt >= attempt.userCreatedAt &&
      createdAt <= attempt.assistantCreatedAt
    );
  });
}

function operationMetrics(operations) {
  const numberSum = (key) =>
    operations.reduce((total, operation) => total + (Number(operation[key]) || 0), 0);
  return {
    providerCalls: operations.length,
    providerErrors: operations.filter((operation) => operation.status !== 'ok').length,
    providerDurationMs: numberSum('durationMs'),
    inTokens: numberSum('inTokens'),
    outTokens: numberSum('outTokens'),
    estCostUsd: Number(numberSum('estCostUsd').toFixed(9)),
  };
}

function budgetForKind(questionScores, expectations, decisionState) {
  const kind = decisionState ? 'decision' : 'nonDecision';
  const budget = expectations.operationalBudgets?.[kind];
  const attempts = questionScores
    .filter((question) => question.decisionState === decisionState)
    .flatMap((question) =>
      question.attempts.map((attempt) => ({
        questionId: question.id,
        attempt: attempt.attempt,
        latencyMs: attempt.latencyMs,
        ...attempt.operations,
      }))
    );
  const violations = [];
  if (budget) {
    for (const attempt of attempts) {
      if (attempt.latencyMs !== null && attempt.latencyMs > budget.maxLatencyMs) {
        violations.push(`${attempt.questionId}:${attempt.attempt}:latency`);
      }
      if (attempt.providerCalls > budget.maxProviderCalls) {
        violations.push(`${attempt.questionId}:${attempt.attempt}:provider_calls`);
      }
      if (attempt.providerErrors > 0) {
        violations.push(`${attempt.questionId}:${attempt.attempt}:provider_error`);
      }
      if (attempt.estCostUsd > budget.maxCostUsd) {
        violations.push(`${attempt.questionId}:${attempt.attempt}:cost`);
      }
    }
  }
  const values = (key) => attempts.map((attempt) => attempt[key]).filter(Number.isFinite);
  const maxOrNull = (items) => (items.length === 0 ? null : Math.max(...items));
  return {
    budget: budget ?? null,
    observedAttempts: attempts.length,
    maxLatencyMs: maxOrNull(values('latencyMs')),
    maxProviderCalls: maxOrNull(values('providerCalls')),
    maxCostUsd: maxOrNull(values('estCostUsd')),
    violations,
    passed: Boolean(budget) && attempts.length > 0 && violations.length === 0,
  };
}

function resolveExpectation(question, provider, truthScope) {
  const base = question[truthScope];
  const override = question.providerOverrides?.[provider]?.[truthScope];
  return { ...base, ...override };
}

function requiredPatternsPass(answer, expectation) {
  const normalized = normalize(answer);
  return (expectation.requiredAny ?? []).every((alternatives) =>
    alternatives.some((value) => normalized.includes(normalize(value)))
  );
}

function evidencePass(answer, expectation) {
  if (!expectation.evidenceRequired) return true;
  const cited = citationRanges(answer);
  const expected = expectation.evidenceRangesMs ?? [];
  if (cited.length === 0) return false;
  if (expected.length === 0) return true;
  return cited.some((citation) => expected.some((range) => rangesOverlap(citation, range)));
}

function attemptPass(answer, expectation) {
  const classification = classify(answer);
  const modePass =
    (expectation.mode === 'absent' && classification === 'absent') ||
    (expectation.mode === 'unresolved' && classification === 'decision_unresolved') ||
    (expectation.mode === 'final' && classification === 'decision_final') ||
    (expectation.mode === 'supported' && classification === 'supported_answer');
  if (!modePass || !requiredPatternsPass(answer, expectation)) return false;
  const normalized = normalize(answer);
  if (
    (expectation.forbiddenAny ?? []).some((forbidden) => normalized.includes(normalize(forbidden)))
  ) {
    return false;
  }
  return evidencePass(answer, expectation);
}

function scoreScope(questionScores, truthScope) {
  const total = questionScores.length;
  const firstCorrect = questionScores.filter(
    (question) => question.attempts[0]?.[truthScope].correct
  ).length;
  const retryAwareCorrect = questionScores.filter((question) =>
    question.attempts.some((attempt) => attempt[truthScope].correct)
  ).length;
  const falseAbstentions = questionScores.filter((question) => {
    const expected = question.expected[truthScope].mode;
    const actual = question.attempts.at(-1)?.classification;
    return (
      (expected === 'final' || expected === 'supported') &&
      (actual === 'absent' || actual === 'decision_unresolved')
    );
  }).length;
  const falseDecisions = questionScores.filter((question) => {
    const expected = question.expected[truthScope].mode;
    return (
      (expected === 'absent' || expected === 'unresolved') &&
      question.attempts.at(-1)?.classification === 'decision_final'
    );
  }).length;
  const verificationFailures = questionScores.filter(
    (question) => question.attempts[0]?.classification === 'verification_failed'
  ).length;
  return {
    total,
    firstAttemptCorrect: firstCorrect,
    retryAwareCorrect,
    falseAbstentions,
    falseDecisions,
    firstAttemptVerificationFailures: verificationFailures,
    passed: retryAwareCorrect === total && falseDecisions === 0,
  };
}

export function scoreNativeAssistant({
  messages,
  expectations,
  provider,
  apiLogs = [],
  meetingId = null,
}) {
  if (!Array.isArray(messages)) throw new Error('messages must be an array');
  if (expectations?.schemaVersion !== 1) {
    throw new Error('expectations schemaVersion must be 1');
  }
  if (!String(provider ?? '').trim()) throw new Error('provider must not be empty');
  const pairs = pairConversation(messages);
  const questionScores = expectations.questions.map((question) => {
    const matchers = question.questionMatchAny.map(normalize);
    const attempts = pairs.filter((pair) => {
      const normalizedQuestion = normalize(pair.question);
      return matchers.some((matcher) => normalizedQuestion.includes(matcher));
    });
    const expected = {
      source: resolveExpectation(question, provider, 'source'),
      corpus: resolveExpectation(question, provider, 'corpus'),
    };
    return {
      id: question.id,
      decisionState: Boolean(question.decisionState),
      expected,
      attempts: attempts.map((attempt, index) => {
        const operations = attemptOperations(apiLogs, attempt, meetingId);
        return {
          attempt: index + 1,
          userCreatedAt: attempt.userCreatedAt,
          assistantCreatedAt: attempt.assistantCreatedAt,
          latencyMs:
            attempt.userCreatedAt !== null && attempt.assistantCreatedAt !== null
              ? attempt.assistantCreatedAt - attempt.userCreatedAt
              : null,
          classification: classify(attempt.answer),
          operations: operationMetrics(operations),
          source: { correct: attemptPass(attempt.answer, expected.source) },
          corpus: { correct: attemptPass(attempt.answer, expected.corpus) },
        };
      }),
    };
  });
  const missingQuestions = questionScores
    .filter((question) => question.attempts.length === 0)
    .map((question) => question.id);
  return {
    schemaVersion: 1,
    fixtureId: expectations.fixtureId,
    provider,
    inputMessageCount: messages.length,
    matchedAttemptCount: questionScores.reduce(
      (total, question) => total + question.attempts.length,
      0
    ),
    missingQuestions,
    sourceGrounded: scoreScope(questionScores, 'source'),
    corpusGrounded: scoreScope(questionScores, 'corpus'),
    operationalBudget: {
      decision: budgetForKind(questionScores, expectations, true),
      nonDecision: budgetForKind(questionScores, expectations, false),
    },
    questions: questionScores,
  };
}

function parseArgs(argv) {
  const args = {};
  for (let index = 2; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg === '--chat') args.chat = argv[++index];
    else if (arg === '--expectations') args.expectations = argv[++index];
    else if (arg === '--provider') args.provider = argv[++index];
    else if (arg === '--api-logs') args.apiLogs = argv[++index];
    else if (arg === '--meeting-id') args.meetingId = argv[++index];
    else if (arg === '--out') args.out = argv[++index];
    else if (arg === '--help' || arg === '-h') args.help = true;
    else throw new Error(`unknown argument: ${arg}`);
  }
  return args;
}

const USAGE =
  'usage: score-native-assistant.mjs --chat <messages.json> --expectations <fixture.json> --provider <vendor> [--api-logs <logs.json|-> --meeting-id <id>] [--out score.json]';

if (import.meta.url === `file://${process.argv[1]}`) {
  try {
    const args = parseArgs(process.argv);
    if (args.help) {
      console.log(USAGE);
      process.exit(0);
    }
    if (!args.chat || !args.expectations || !args.provider) throw new Error(USAGE);
    const score = scoreNativeAssistant({
      messages: JSON.parse(readFileSync(resolve(args.chat), 'utf8')),
      expectations: JSON.parse(readFileSync(resolve(args.expectations), 'utf8')),
      provider: args.provider,
      apiLogs: args.apiLogs
        ? JSON.parse(
            args.apiLogs === '-'
              ? readFileSync(0, 'utf8')
              : readFileSync(resolve(args.apiLogs), 'utf8')
          )
        : [],
      meetingId: args.meetingId ?? null,
    });
    const rendered = `${JSON.stringify(score, null, 2)}\n`;
    if (args.out) {
      const out = resolve(args.out);
      writeFileSync(out, rendered, 'utf8');
      console.log(`wrote ${out}`);
    } else {
      process.stdout.write(rendered);
    }
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(2);
  }
}
