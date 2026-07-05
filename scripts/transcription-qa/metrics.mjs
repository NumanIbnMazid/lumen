#!/usr/bin/env node
import { readFileSync } from 'node:fs';

export function normalizeTranscript(text) {
  return String(text ?? '')
    .toLowerCase()
    .replace(/[\u2018\u2019]/g, "'")
    .replace(/[\u201c\u201d]/g, '"')
    .replace(/[^\p{L}\p{N}\s']/gu, ' ')
    .replace(/\s+/g, ' ')
    .trim();
}

function editDistance(a, b) {
  const prev = Array.from({ length: b.length + 1 }, (_, i) => i);
  const curr = Array.from({ length: b.length + 1 }, () => 0);
  for (let i = 1; i <= a.length; i += 1) {
    curr[0] = i;
    for (let j = 1; j <= b.length; j += 1) {
      const cost = a[i - 1] === b[j - 1] ? 0 : 1;
      curr[j] = Math.min(prev[j] + 1, curr[j - 1] + 1, prev[j - 1] + cost);
    }
    for (let j = 0; j <= b.length; j += 1) prev[j] = curr[j];
  }
  return prev[b.length];
}

export function wordErrorRate(reference, hypothesis) {
  const ref = normalizeTranscript(reference).split(' ').filter(Boolean);
  const hyp = normalizeTranscript(hypothesis).split(' ').filter(Boolean);
  if (ref.length === 0) return hyp.length === 0 ? 0 : 1;
  return editDistance(ref, hyp) / ref.length;
}

export function characterErrorRate(reference, hypothesis) {
  const ref = [...normalizeTranscript(reference).replace(/\s+/g, '')];
  const hyp = [...normalizeTranscript(hypothesis).replace(/\s+/g, '')];
  if (ref.length === 0) return hyp.length === 0 ? 0 : 1;
  return editDistance(ref, hyp) / ref.length;
}

export function percentile(values, p) {
  if (values.length === 0) return null;
  const sorted = [...values].sort((a, b) => a - b);
  const rank = (p / 100) * (sorted.length - 1);
  const lo = Math.floor(rank);
  const hi = Math.ceil(rank);
  if (lo === hi) return sorted[lo];
  return sorted[lo] + (sorted[hi] - sorted[lo]) * (rank - lo);
}

export function summarizeFixture(fixture) {
  const segments = fixture.segments ?? [];
  const words = segments.reduce(
    (sum, segment) =>
      sum + normalizeTranscript(segment.reference).split(' ').filter(Boolean).length,
    0
  );
  const chars = segments.reduce(
    (sum, segment) => sum + normalizeTranscript(segment.reference).replace(/\s+/g, '').length,
    0
  );
  const wordErrors = segments.reduce((sum, segment) => {
    const ref = normalizeTranscript(segment.reference).split(' ').filter(Boolean);
    return sum + Math.round(wordErrorRate(segment.reference, segment.hypothesis) * ref.length);
  }, 0);
  const charErrors = segments.reduce((sum, segment) => {
    const ref = [...normalizeTranscript(segment.reference).replace(/\s+/g, '')];
    return sum + Math.round(characterErrorRate(segment.reference, segment.hypothesis) * ref.length);
  }, 0);
  const latencies = segments
    .map((segment) => Number(segment.captionFinalizedAtMs) - Number(segment.audioEndMs))
    .filter((n) => Number.isFinite(n) && n >= 0);
  const metrics = {
    fixtureId: fixture.fixtureId,
    plan: fixture.plan,
    region: fixture.region,
    language: fixture.language,
    latencyMode: fixture.latencyMode,
    accuracyMode: fixture.accuracyMode,
    segmentCount: segments.length,
    wer: words === 0 ? 0 : wordErrors / words,
    cer: chars === 0 ? 0 : charErrors / chars,
    p50LatencyMs: percentile(latencies, 50),
    p95LatencyMs: percentile(latencies, 95),
  };
  const t = fixture.thresholds ?? {};
  const checks = [
    ['wer', metrics.wer, t.maxWer],
    ['cer', metrics.cer, t.maxCer],
    ['p50LatencyMs', metrics.p50LatencyMs, t.maxP50LatencyMs],
    ['p95LatencyMs', metrics.p95LatencyMs, t.maxP95LatencyMs],
  ].map(([name, value, max]) => ({
    name,
    value,
    max: max ?? null,
    pass: max == null || value == null || value <= max,
  }));
  return { metrics, checks, pass: checks.every((check) => check.pass) };
}

function parseArgs(argv) {
  const args = { json: false, files: [] };
  for (let i = 2; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--json') args.json = true;
    else args.files.push(arg);
  }
  return args;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const args = parseArgs(process.argv);
  if (args.files.length === 0) {
    console.error('Usage: node scripts/transcription-qa/metrics.mjs [--json] <fixture.json> [...]');
    process.exit(2);
  }
  const results = args.files.map((file) =>
    summarizeFixture(JSON.parse(readFileSync(file, 'utf8')))
  );
  if (args.json) {
    console.log(JSON.stringify(results, null, 2));
  } else {
    for (const result of results) {
      const m = result.metrics;
      console.log(`# ${m.fixtureId} ${result.pass ? 'PASS' : 'FAIL'}`);
      console.log(
        `plan=${m.plan} region=${m.region} language=${m.language} latency=${m.latencyMode} accuracy=${m.accuracyMode}`
      );
      console.log(
        `segments=${m.segmentCount} wer=${m.wer.toFixed(4)} cer=${m.cer.toFixed(4)} p50=${Math.round(m.p50LatencyMs ?? 0)}ms p95=${Math.round(m.p95LatencyMs ?? 0)}ms`
      );
      for (const check of result.checks) {
        console.log(
          `- ${check.name}: ${check.pass ? 'pass' : 'fail'} (${check.value} <= ${check.max})`
        );
      }
    }
  }
  if (results.some((result) => !result.pass)) process.exit(1);
}
