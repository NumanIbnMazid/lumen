#!/usr/bin/env node
// LUM-0137 — freeze transcript and meeting-intelligence truth from QMSum.
//
// QMSum retains AMI's non-speech markers inside transcript text. Those markers
// are useful annotation metadata, but they are not spoken words and therefore
// must not enter the ASR reference. This script makes the derivation explicit,
// deterministic, and testable instead of relying on a one-off shell command.

import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';

function requireArray(value, name) {
  if (!Array.isArray(value)) throw new Error(`QMSum ${name} must be an array`);
  return value;
}

export function stripAnnotationMarkers(text) {
  return String(text ?? '')
    .replace(/\{[^}]*\}/g, '')
    .replace(/\s+/g, ' ')
    .trim();
}

export function buildReference(qmsum) {
  const turns = requireArray(qmsum?.meeting_transcripts, 'meeting_transcripts');
  if (turns.length === 0) throw new Error('QMSum meeting_transcripts must not be empty');
  const reference = turns
    .map((turn) => stripAnnotationMarkers(turn?.content))
    .join(' ')
    .replace(/\s+/g, ' ')
    .trim();
  return `${reference}\n`;
}

export function buildTruth(qmsum, meeting) {
  const turns = requireArray(qmsum?.meeting_transcripts, 'meeting_transcripts');
  const general = requireArray(qmsum?.general_query_list, 'general_query_list');
  const specific = requireArray(qmsum?.specific_query_list, 'specific_query_list');
  const topics = requireArray(qmsum?.topic_list, 'topic_list');
  if (turns.length === 0) throw new Error('QMSum meeting_transcripts must not be empty');
  if (general.length === 0) throw new Error('QMSum general_query_list must not be empty');

  return {
    meeting,
    corpus: 'AMI Meeting Corpus (CC BY 4.0)',
    annotations: 'QMSum (MIT), Yale-LILY',
    speakers: [...new Set(turns.map((turn) => String(turn?.speaker ?? '').trim()).filter(Boolean))],
    general_summary: String(general[0]?.answer ?? '').trim(),
    specific_queries: specific.map(({ query, answer, relevant_text_span }) => ({
      query: String(query ?? '').trim(),
      answer: String(answer ?? '').trim(),
      ...(Array.isArray(relevant_text_span) ? { relevant_text_span } : {}),
    })),
    topics: topics.map(({ topic, relevant_text_span }) => ({
      topic: String(topic ?? '').trim(),
      ...(Array.isArray(relevant_text_span) ? { relevant_text_span } : {}),
    })),
  };
}

function parseArgs(argv) {
  const args = {};
  for (let index = 2; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg === '--input') args.input = argv[++index];
    else if (arg === '--out') args.out = argv[++index];
    else if (arg === '--meeting') args.meeting = argv[++index];
    else if (arg === '--help' || arg === '-h') args.help = true;
    else throw new Error(`unknown argument: ${arg}`);
  }
  return args;
}

const USAGE =
  'usage: build-qmsum-fixture.mjs --input <meeting.json> --out <dir> [--meeting TS3004a]';

if (import.meta.url === `file://${process.argv[1]}`) {
  try {
    const args = parseArgs(process.argv);
    if (args.help) {
      console.log(USAGE);
      process.exit(0);
    }
    if (!args.input || !args.out) throw new Error(USAGE);

    const input = resolve(args.input);
    const out = resolve(args.out);
    const meeting = args.meeting ?? basename(input, '.json');
    const slug = meeting.toLowerCase();
    const qmsum = JSON.parse(readFileSync(input, 'utf8'));
    const reference = buildReference(qmsum);
    const truth = buildTruth(qmsum, meeting);

    mkdirSync(out, { recursive: true });
    const referencePath = join(out, `ami-${slug}.reference.txt`);
    const truthPath = join(out, `ami-${slug}.truth.json`);
    writeFileSync(referencePath, reference, 'utf8');
    writeFileSync(truthPath, `${JSON.stringify(truth, null, 1)}\n`, 'utf8');
    console.log(`wrote ${referencePath}`);
    console.log(`wrote ${truthPath}`);
    console.log(
      `turns=${qmsum.meeting_transcripts.length} speakers=${truth.speakers.length} reference_words=${
        reference.trim().split(/\s+/).filter(Boolean).length
      }`
    );
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(2);
  }
}
