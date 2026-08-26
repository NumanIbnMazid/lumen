#!/usr/bin/env node
// LUM-0140 — score persisted native recap sections/actions against labelled claims.

import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { inflateSync } from 'node:zlib';

function decodeStoredText(value) {
  const text = String(value ?? '');
  if (!text.startsWith('LZ1:')) return text;
  try {
    return inflateSync(Buffer.from(text.slice(4).trim(), 'base64')).toString('utf8');
  } catch (error) {
    throw new Error(
      `invalid LZ1 recap content: ${error instanceof Error ? error.message : String(error)}`
    );
  }
}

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

function citationRanges(value) {
  const ranges = [];
  for (const match of String(value ?? '').matchAll(/\[([^\]]+)\]/gu)) {
    for (const item of match[1].split(',')) {
      const range = item
        .trim()
        .match(/^(\d{1,2}:\d{2}(?::\d{2})?)(?:\s*-\s*(\d{1,2}:\d{2}(?::\d{2})?))?$/u);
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

function recapLines(sections, actions) {
  const lines = [];
  for (const section of sections) {
    const title = String(section.title ?? '');
    for (const raw of decodeStoredText(section.content).split('\n')) {
      if (!normalize(raw)) continue;
      lines.push({
        raw,
        normalized: normalize(raw),
        sectionTitle: title,
        normalizedSectionTitle: normalize(title),
        actionItem: false,
      });
    }
  }
  for (const action of actions) {
    const raw = decodeStoredText(typeof action === 'string' ? action : action.text);
    if (!normalize(raw)) continue;
    lines.push({
      raw,
      normalized: normalize(raw),
      sectionTitle: 'action_items',
      normalizedSectionTitle: 'action items',
      actionItem: true,
    });
  }
  return lines;
}

function alternativesPresent(normalized, requiredAny = []) {
  return requiredAny.every((alternatives) =>
    alternatives.some((alternative) => normalized.includes(normalize(alternative)))
  );
}

function lineMatchesSurface(line, surface) {
  if (surface === 'any') return true;
  if (surface === 'decision') {
    return (
      /\b(decision|decisions|motion|motions|approval|approvals)\b/u.test(
        line.normalizedSectionTitle
      ) ||
      /\b(decided|agreed|approved|rejected|chose|chosen|final decision)\b/u.test(line.normalized)
    );
  }
  return (
    line.actionItem ||
    /\b(action|actions|commitment|commitments|next steps?|follow ups?)\b/u.test(
      line.normalizedSectionTitle
    ) ||
    /\b(assigned|responsible|owns|owner|committed|will research)\b/u.test(line.normalized)
  );
}

function matchingLines(lines, claim) {
  return lines.filter(
    (line) =>
      lineMatchesSurface(line, claim.surface ?? 'any') &&
      alternativesPresent(line.normalized, claim.requiredAny)
  );
}

function evidencePass(lines, claim) {
  if (!claim.evidenceRequired) return true;
  const expected = claim.evidenceRangesMs ?? [];
  return lines.some((line) =>
    citationRanges(line.raw).some(
      (citation) =>
        expected.length === 0 ||
        expected.some((expectedRange) => rangesOverlap(citation, expectedRange))
    )
  );
}

function forbiddenViolations(lines, rules) {
  const violations = [];
  for (const rule of rules ?? []) {
    const hit = lines.some((line) => {
      if (rule.surface && !lineMatchesSurface(line, rule.surface)) return false;
      if (!alternativesPresent(line.normalized, rule.allAny)) return false;
      return !(rule.unlessAny ?? []).some((value) => line.normalized.includes(normalize(value)));
    });
    if (hit) violations.push({ id: rule.id, kind: rule.kind ?? 'contradiction' });
  }
  return violations;
}

function percentage(numerator, denominator) {
  return denominator === 0 ? 100 : Math.round((numerator / denominator) * 100);
}

export function scoreNativeRecap({ sections, actions, expectations, label = null }) {
  if (!Array.isArray(sections)) throw new Error('sections must be an array');
  if (!Array.isArray(actions)) throw new Error('actions must be an array');
  if (expectations?.schemaVersion !== 1) {
    throw new Error('expectations schemaVersion must be 1');
  }
  const lines = recapLines(sections, actions);
  const claims = expectations.claims.map((claim) => {
    const matches = matchingLines(lines, claim);
    return {
      id: claim.id,
      category: claim.category,
      matched: matches.length > 0,
      evidenceValid: matches.length > 0 && evidencePass(matches, claim),
      matchedSurfaceCount: matches.length,
    };
  });
  const required = claims.filter((claim) => claim.category !== 'optional');
  const decisions = required.filter((claim) => claim.category === 'decision');
  const actionsRequired = required.filter((claim) => claim.category === 'action');
  const violations = forbiddenViolations(lines, expectations.forbiddenLineCombinations);
  const contradictions = violations.map((violation) => violation.id);
  const falseDecisionCount = violations.filter(
    (violation) => violation.kind === 'false_decision'
  ).length;
  const matched = (items) => items.filter((item) => item.matched).length;
  const cited = required.filter((claim) => claim.evidenceValid).length;
  const matchedDecisions = matched(decisions);
  const decisionPrecisionDenominator = matchedDecisions + falseDecisionCount;
  const dimensions = {
    claimCoverage: percentage(matched(required), required.length),
    decisionCoverage: percentage(matched(decisions), decisions.length),
    actionCoverage: percentage(matched(actionsRequired), actionsRequired.length),
    ownerAccuracy: percentage(
      actionsRequired.filter((claim) => claim.evidenceValid).length,
      actionsRequired.length
    ),
    decisionPrecision:
      decisionPrecisionDenominator === 0
        ? null
        : percentage(matchedDecisions, decisionPrecisionDenominator),
    evidenceQuality: percentage(cited, required.length),
    groundedness: contradictions.length === 0 ? 100 : 0,
  };
  const findings = [
    ...required.filter((claim) => !claim.matched).map((claim) => `missing:${claim.id}`),
    ...required
      .filter((claim) => claim.matched && !claim.evidenceValid)
      .map((claim) => `invalid_evidence:${claim.id}`),
    ...contradictions.map((id) => `contradiction:${id}`),
  ];
  return {
    schemaVersion: 1,
    fixtureId: expectations.fixtureId,
    label,
    sectionCount: sections.length,
    actionItemCount: actions.length,
    dimensions,
    counts: {
      requiredClaims: required.length,
      matchedClaims: matched(required),
      contradictionCount: contradictions.length,
      falseDecisionCount,
    },
    contradictions,
    passed:
      dimensions.claimCoverage === 100 &&
      dimensions.evidenceQuality === 100 &&
      dimensions.groundedness === 100,
    claims,
    findings,
  };
}

function readJsonOrEmpty(path) {
  const text = readFileSync(resolve(path), 'utf8').trim();
  return text ? JSON.parse(text) : [];
}

function parseArgs(argv) {
  const args = {};
  for (let index = 2; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg === '--sections') args.sections = argv[++index];
    else if (arg === '--actions') args.actions = argv[++index];
    else if (arg === '--expectations') args.expectations = argv[++index];
    else if (arg === '--label') args.label = argv[++index];
    else if (arg === '--out') args.out = argv[++index];
    else if (arg === '--help' || arg === '-h') args.help = true;
    else throw new Error(`unknown argument: ${arg}`);
  }
  return args;
}

const USAGE =
  'usage: score-native-recap.mjs --sections <sections.json> --actions <actions.json> --expectations <fixture.json> [--label name] [--out score.json]';

if (import.meta.url === `file://${process.argv[1]}`) {
  try {
    const args = parseArgs(process.argv);
    if (args.help) {
      console.log(USAGE);
      process.exit(0);
    }
    if (!args.sections || !args.actions || !args.expectations) throw new Error(USAGE);
    const score = scoreNativeRecap({
      sections: readJsonOrEmpty(args.sections),
      actions: readJsonOrEmpty(args.actions),
      expectations: readJsonOrEmpty(args.expectations),
      label: args.label ?? null,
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
