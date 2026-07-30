#!/usr/bin/env node
// LUM-0137 — deterministic lexical evidence scan for frozen fragile claims.
//
// This deliberately does not pretend to perform semantic grading. A hit means
// one predeclared accepted surface form survived in the terminal transcript;
// "not_found" still requires a human/LLM audit for paraphrases and wrong facts.

import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { foldSpokenNumbers } from './meeting-conventions.mjs';

const DIGITS = new Map([
  ['٠', '0'],
  ['١', '1'],
  ['٢', '2'],
  ['٣', '3'],
  ['٤', '4'],
  ['٥', '5'],
  ['٦', '6'],
  ['٧', '7'],
  ['٨', '8'],
  ['٩', '9'],
  ['۰', '0'],
  ['۱', '1'],
  ['۲', '2'],
  ['۳', '3'],
  ['۴', '4'],
  ['۵', '5'],
  ['۶', '6'],
  ['۷', '7'],
  ['۸', '8'],
  ['۹', '9'],
]);

export function normalizeClaimEvidence(text) {
  const normalized = [...String(text ?? '').normalize('NFKC')]
    .map((character) => DIGITS.get(character) ?? character)
    .join('')
    .toLocaleLowerCase('en')
    .replaceAll('€', ' euro ')
    .replace(/\beuros?\b/gu, 'euro')
    .replace(/[\p{P}\p{S}]+/gu, ' ')
    .replace(/\s+/gu, ' ')
    .trim();
  return foldSpokenNumbers(normalized);
}

function reportHypothesis(report) {
  if (String(report?.hypothesis ?? '').trim()) return String(report.hypothesis);
  return (Array.isArray(report?.segments) ? report.segments : [])
    .map((segment) => String(segment?.text ?? '').trim())
    .filter(Boolean)
    .join(' ');
}

function containsNormalizedPhrase(hypothesis, variant) {
  return ` ${hypothesis} `.includes(` ${variant} `);
}

export function scanFragileClaims({ report, fixture }) {
  if (!Array.isArray(fixture?.claims) || fixture.claims.length === 0)
    throw new Error('fixture claims must not be empty');
  const hypothesis = normalizeClaimEvidence(reportHypothesis(report));
  if (!hypothesis) throw new Error('terminal hypothesis must not be empty');

  const claims = fixture.claims.map((claim) => {
    const variants = (Array.isArray(claim.acceptedVariants) ? claim.acceptedVariants : [])
      .map((variant) => ({
        source: String(variant),
        normalized: normalizeClaimEvidence(variant),
      }))
      .filter((variant) => variant.normalized);
    const matched = variants.filter((variant) =>
      containsNormalizedPhrase(hypothesis, variant.normalized)
    );
    return {
      id: claim.id,
      category: claim.category,
      importance: claim.importance,
      expectedDownstreamUse: claim.expectedDownstreamUse,
      status: matched.length > 0 ? 'accepted_variant_present' : 'not_found',
      matchedVariants: matched.map((variant) => variant.source),
      acceptedVariants: variants.map((variant) => variant.source),
      sourceTurnIndices: claim.sourceTurnIndices ?? [],
    };
  });

  const found = claims.filter((claim) => claim.status === 'accepted_variant_present');
  return {
    schemaVersion: 1,
    fixtureId: fixture.fixtureId ?? null,
    meetingId: report?.meeting?.id ?? null,
    method: 'normalized_exact_accepted_variant_scan',
    limitation:
      'Lexical evidence only. not_found is not a semantic missing/wrong verdict; review paraphrases, competing values, ownership and context manually before downstream generation.',
    counts: {
      total: claims.length,
      acceptedVariantPresent: found.length,
      notFound: claims.length - found.length,
      criticalTotal: claims.filter((claim) => claim.importance === 'critical').length,
      criticalAcceptedVariantPresent: found.filter((claim) => claim.importance === 'critical')
        .length,
    },
    claims,
  };
}

function parseArgs(argv) {
  const args = {};
  for (let index = 2; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg === '--report') args.report = argv[++index];
    else if (arg === '--claims') args.claims = argv[++index];
    else if (arg === '--out') args.out = argv[++index];
    else if (arg === '--help' || arg === '-h') args.help = true;
    else throw new Error(`unknown argument: ${arg}`);
  }
  return args;
}

const USAGE =
  'usage: scan-fragile-claims.mjs --report <native.json> --claims <frozen-claims.json> [--out scan.json]';

if (import.meta.url === `file://${process.argv[1]}`) {
  try {
    const args = parseArgs(process.argv);
    if (args.help) {
      console.log(USAGE);
      process.exit(0);
    }
    if (!args.report || !args.claims) throw new Error(USAGE);
    const scan = scanFragileClaims({
      report: JSON.parse(readFileSync(resolve(args.report), 'utf8')),
      fixture: JSON.parse(readFileSync(resolve(args.claims), 'utf8')),
    });
    const rendered = `${JSON.stringify(scan, null, 2)}\n`;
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
