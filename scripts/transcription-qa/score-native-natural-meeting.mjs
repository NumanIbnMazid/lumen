#!/usr/bin/env node
// LUM-0137 — raw WER/CER for a terminal native meeting, bounded to AMI truth.

import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { normalizeMeetingConventions } from './meeting-conventions.mjs';
import { characterErrorRate, normalizeTranscript, wordErrorRate } from './metrics.mjs';

function wordCount(text) {
  return normalizeTranscript(text).split(' ').filter(Boolean).length;
}

function accuracy(reference, hypothesis) {
  return {
    referenceWords: wordCount(reference),
    hypothesisWords: wordCount(hypothesis),
    wer: wordErrorRate(reference, hypothesis),
    cer: characterErrorRate(reference, hypothesis),
  };
}

function reassembleLexicalEvidence(evidence) {
  const tokenTexts = evidence.map((token) => String(token.text ?? ''));
  const isLeadingSpaceTokenStream = tokenTexts.some((text) => /^\s/u.test(text));
  return (isLeadingSpaceTokenStream ? tokenTexts.join('') : tokenTexts.join(' ')).trim();
}

export function scoreNativeNaturalMeeting({ report, reference, wordTruth }) {
  if (!String(reference ?? '').trim()) throw new Error('reference must not be empty');
  if (!Array.isArray(wordTruth) || wordTruth.length === 0)
    throw new Error('word truth must not be empty');
  const starts = wordTruth.map((word) => Number(word.start) * 1000).filter(Number.isFinite);
  const ends = wordTruth.map((word) => Number(word.end) * 1000).filter(Number.isFinite);
  if (starts.length === 0 || ends.length === 0) throw new Error('word truth has no valid times');
  const annotatedWindowMs = {
    start: Math.round(Math.min(...starts)),
    end: Math.round(Math.max(...ends)),
  };
  const segments = Array.isArray(report?.segments) ? report.segments : [];
  const included = segments
    .filter(
      (segment) =>
        Number(segment.end_ms) > annotatedWindowMs.start &&
        Number(segment.start_ms) < annotatedWindowMs.end
    )
    .sort(
      (a, b) =>
        Number(a.start_ms) - Number(b.start_ms) ||
        Number(a.end_ms) - Number(b.end_ms) ||
        String(a.id ?? '').localeCompare(String(b.id ?? ''))
    );
  const hypothesis = included
    .map((segment) => String(segment.text ?? '').trim())
    .filter(Boolean)
    .join(' ');
  const conventionReference = normalizeMeetingConventions(reference);
  const conventionHypothesis = normalizeMeetingConventions(hypothesis);
  let lexicalRows = 0;
  let rowFallbacks = 0;
  let excludedLexicalTokens = 0;
  const timingTrimmedHypothesis = included
    .map((segment) => {
      const evidence = Array.isArray(segment.lexical_evidence) ? segment.lexical_evidence : [];
      if (evidence.length === 0) {
        rowFallbacks += 1;
        return String(segment.text ?? '').trim();
      }
      lexicalRows += 1;
      const intersecting = evidence.filter((token) => {
        const start = Number(token.start_ms);
        const end = Number(token.end_ms);
        return (
          Number.isFinite(start) &&
          Number.isFinite(end) &&
          end > annotatedWindowMs.start &&
          start < annotatedWindowMs.end
        );
      });
      excludedLexicalTokens += evidence.length - intersecting.length;
      return reassembleLexicalEvidence(intersecting);
    })
    .filter(Boolean)
    .join(' ');
  const conventionTimingTrimmedHypothesis = normalizeMeetingConventions(timingTrimmedHypothesis);

  return {
    schemaVersion: 1,
    meetingId: report?.meeting?.id ?? null,
    annotatedWindowMs,
    windowing: 'row_intersection',
    windowingLimitation:
      'A transcript row crossing an annotation boundary is included whole because the relational row has no per-word trim point.',
    includedRows: included.length,
    excludedRows: segments.length - included.length,
    raw: accuracy(reference, hypothesis),
    conventionNormalized: {
      definition:
        'Lowercase/punctuation normalization plus explicit AMI cut-off and filler/backchannel removal and deterministic spoken-cardinal folding; content-bearing right/okay are retained.',
      ...accuracy(conventionReference, conventionHypothesis),
    },
    timingTrimmed: {
      method: 'lexical_evidence_intersection_with_row_fallback',
      limitation:
        'Rows without lexical evidence still fall back to whole-row intersection; token timing does not resolve reference-speaker overlap.',
      lexicalRows,
      rowFallbacks,
      excludedLexicalTokens,
      raw: accuracy(reference, timingTrimmedHypothesis),
      conventionNormalized: accuracy(conventionReference, conventionTimingTrimmedHypothesis),
      hypothesis: timingTrimmedHypothesis,
    },
    hypothesis,
  };
}

function parseArgs(argv) {
  const args = {};
  for (let index = 2; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg === '--report') args.report = argv[++index];
    else if (arg === '--reference') args.reference = argv[++index];
    else if (arg === '--word-truth') args.wordTruth = argv[++index];
    else if (arg === '--out') args.out = argv[++index];
    else if (arg === '--help' || arg === '-h') args.help = true;
    else throw new Error(`unknown argument: ${arg}`);
  }
  return args;
}

const USAGE =
  'usage: score-native-natural-meeting.mjs --report <native.json> --reference <reference.txt> --word-truth <word-truth.json> [--out score.json]';

if (import.meta.url === `file://${process.argv[1]}`) {
  try {
    const args = parseArgs(process.argv);
    if (args.help) {
      console.log(USAGE);
      process.exit(0);
    }
    if (!args.report || !args.reference || !args.wordTruth) throw new Error(USAGE);
    const score = scoreNativeNaturalMeeting({
      report: JSON.parse(readFileSync(resolve(args.report), 'utf8')),
      reference: readFileSync(resolve(args.reference), 'utf8'),
      wordTruth: JSON.parse(readFileSync(resolve(args.wordTruth), 'utf8')),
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
