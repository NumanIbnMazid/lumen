#!/usr/bin/env node
// LUM-0137 — score what the user sees: one speaker owner per product row.
//
// This is deliberately NOT labelled DER. AMI can contain simultaneous speech,
// while Lumen renders one owner for a transcript row. Each row is scored
// against the truth speaker with the most lexical speech in that row, after an
// optimal one-to-one mapping from anonymous product clusters to truth speakers.

import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

function toMs(seconds) {
  return Math.round(Number(seconds) * 1000);
}

function mergeSpans(spans) {
  const sorted = [...spans].sort((a, b) => a.start - b.start || a.end - b.end);
  const merged = [];
  for (const span of sorted) {
    const last = merged[merged.length - 1];
    if (last && span.start <= last.end) last.end = Math.max(last.end, span.end);
    else merged.push({ ...span });
  }
  return merged;
}

function overlapMs(start, end, spans) {
  let total = 0;
  for (const span of spans) {
    if (span.end <= start) continue;
    if (span.start >= end) break;
    total += Math.max(0, Math.min(end, span.end) - Math.max(start, span.start));
  }
  return total;
}

export function optimalClusterMapping(predictedIds, truthSpeakers, weights) {
  const predicted = [...predictedIds].sort();
  const truth = [...truthSpeakers].sort();
  const memo = new Map();

  function solve(index, usedMask) {
    const key = `${index}:${usedMask}`;
    if (memo.has(key)) return memo.get(key);
    if (index >= predicted.length) return { score: 0, pairs: [] };
    let best = solve(index + 1, usedMask);
    for (let truthIndex = 0; truthIndex < truth.length; truthIndex += 1) {
      if ((usedMask & (1 << truthIndex)) !== 0) continue;
      const weight = weights.get(predicted[index])?.get(truth[truthIndex]) ?? 0;
      if (weight <= 0) continue;
      const tail = solve(index + 1, usedMask | (1 << truthIndex));
      const candidate = {
        score: weight + tail.score,
        pairs: [[predicted[index], truth[truthIndex]], ...tail.pairs],
      };
      if (candidate.score > best.score) best = candidate;
    }
    memo.set(key, best);
    return best;
  }

  return new Map(solve(0, 0).pairs);
}

function truthSpansBySpeaker(wordTruth) {
  const bySpeaker = new Map();
  for (const word of wordTruth) {
    const speaker = String(word.speaker ?? '').trim();
    const start = toMs(word.start);
    const end = toMs(word.end);
    if (!speaker || !Number.isFinite(start) || !Number.isFinite(end) || end <= start) continue;
    if (!bySpeaker.has(speaker)) bySpeaker.set(speaker, []);
    bySpeaker.get(speaker).push({ start, end });
  }
  return new Map(
    [...bySpeaker.entries()]
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([speaker, spans]) => [speaker, mergeSpans(spans)])
  );
}

export function scoreNativeSpeakerAttribution({ report, wordTruth }) {
  if (!Array.isArray(wordTruth) || wordTruth.length === 0)
    throw new Error('word truth must not be empty');
  const truthBySpeaker = truthSpansBySpeaker(wordTruth);
  if (truthBySpeaker.size === 0) throw new Error('word truth has no valid timed speech');
  const truthSpeakers = [...truthBySpeaker.keys()];
  const speakerById = new Map((report?.speakers ?? []).map((speaker) => [speaker.id, speaker]));
  const rows = [];
  const visiblePredictedIds = new Set();
  const weights = new Map();

  for (const segment of report?.segments ?? []) {
    const start = Number(segment.start_ms);
    const end = Number(segment.end_ms);
    if (!Number.isFinite(start) || !Number.isFinite(end) || end <= start) continue;
    const overlaps = new Map(
      truthSpeakers.map((speaker) => [speaker, overlapMs(start, end, truthBySpeaker.get(speaker))])
    );
    const dominant = [...overlaps.entries()].sort(
      ([speakerA, msA], [speakerB, msB]) => msB - msA || speakerA.localeCompare(speakerB)
    )[0];
    if (!dominant || dominant[1] <= 0) continue;

    const predictedId =
      typeof segment.speaker_id === 'string' && segment.speaker_id.trim()
        ? segment.speaker_id.trim()
        : null;
    const predictedSpeaker = predictedId ? speakerById.get(predictedId) : null;
    const provisional =
      predictedSpeaker &&
      String(predictedSpeaker.match_source ?? '').toLowerCase() === 'provisional';
    const visiblePredictedId = predictedId && !provisional ? predictedId : null;
    if (visiblePredictedId) {
      visiblePredictedIds.add(visiblePredictedId);
      if (!weights.has(visiblePredictedId)) weights.set(visiblePredictedId, new Map());
      for (const [truthSpeaker, ms] of overlaps) {
        weights
          .get(visiblePredictedId)
          .set(truthSpeaker, (weights.get(visiblePredictedId).get(truthSpeaker) ?? 0) + ms);
      }
    }
    rows.push({
      dominantTruthSpeaker: dominant[0],
      scoredSpeechMs: dominant[1],
      predictedId: visiblePredictedId,
    });
  }

  const mapping = optimalClusterMapping(visiblePredictedIds, truthSpeakers, weights);
  let correctMs = 0;
  let confusedMs = 0;
  let unattributedMs = 0;
  for (const row of rows) {
    if (!row.predictedId) unattributedMs += row.scoredSpeechMs;
    else if (mapping.get(row.predictedId) === row.dominantTruthSpeaker)
      correctMs += row.scoredSpeechMs;
    else confusedMs += row.scoredSpeechMs;
  }
  const scoredSpeechMs = correctMs + confusedMs + unattributedMs;
  const share = (value) => (scoredSpeechMs > 0 ? value / scoredSpeechMs : 0);

  return {
    schemaVersion: 1,
    meetingId: report?.meeting?.id ?? null,
    method: 'dominant_truth_speaker_per_product_row',
    formalDer: false,
    limitation:
      'Overlap is reduced to the truth speaker with the most lexical speech in each rendered row; this measures user-visible ownership, not formal diarization error rate.',
    truthSpeakerCount: truthSpeakers.length,
    visiblePredictedClusterCount: visiblePredictedIds.size,
    mappedVisibleClusters: mapping.size,
    unmappedVisibleClusters: visiblePredictedIds.size - mapping.size,
    scoredRows: rows.length,
    scoredSpeechMs,
    correctMs,
    confusedMs,
    unattributedMs,
    correctShare: share(correctMs),
    confusedShare: share(confusedMs),
    unattributedShare: share(unattributedMs),
    clusterMapping: Object.fromEntries(
      [...mapping.entries()].sort(([a], [b]) => a.localeCompare(b))
    ),
  };
}

function parseArgs(argv) {
  const args = {};
  for (let index = 2; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg === '--report') args.report = argv[++index];
    else if (arg === '--word-truth') args.wordTruth = argv[++index];
    else if (arg === '--out') args.out = argv[++index];
    else if (arg === '--help' || arg === '-h') args.help = true;
    else throw new Error(`unknown argument: ${arg}`);
  }
  return args;
}

const USAGE =
  'usage: score-native-speaker-attribution.mjs --report <native.json> --word-truth <word-truth.json> [--out score.json]';

if (import.meta.url === `file://${process.argv[1]}`) {
  try {
    const args = parseArgs(process.argv);
    if (args.help) {
      console.log(USAGE);
      process.exit(0);
    }
    if (!args.report || !args.wordTruth) throw new Error(USAGE);
    const score = scoreNativeSpeakerAttribution({
      report: JSON.parse(readFileSync(resolve(args.report), 'utf8')),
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
