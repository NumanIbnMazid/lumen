#!/usr/bin/env node
// LUM-0056 — bakeoff orchestrator: manifest → adapters → cache → scorer → report.
//
// Two phases so vendor calls (which cost money) happen once and ground truth
// (which is expensive to label) is done once, independently:
//   1. RUN:   call each available vendor on each consented clip; cache raw output
//             keyed by (meetingId, vendor, model). Re-runs reuse the cache.
//   2. SCORE: for clips that have a reference (references/<meetingId>.json),
//             score cached output with the scorer and rank. Clips without a
//             reference are reported "unscored — awaiting ground truth".
//
// Usage:
//   node run-bakeoff.mjs --fixtures .qa-fixtures [--fake] [--out report.md]
//
// Exported functions are pure-ish and unit-tested; main() wires the CLI.

import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { wordErrorRate, characterErrorRate } from './metrics.mjs';
import { diarizationErrorRate } from './scorer.mjs';
import { FakeVendorAdapter, realAdapters } from './adapters.mjs';

export function cacheKey(meetingId, vendorId, model) {
  return `${meetingId}__${vendorId}__${model}`.replace(/[^A-Za-z0-9_.-]/g, '_');
}

/** Run one clip through the available adapters, using/refreshing the cache. */
export async function runClip(clip, adapters, cacheDir, { refresh = false } = {}) {
  const results = [];
  for (const adapter of adapters) {
    if (!adapter.available?.()) {
      results.push({ vendor: adapter.id, status: 'skipped-no-key' });
      continue;
    }
    const cacheFile = (model) =>
      join(cacheDir, `${cacheKey(clip.meetingId, adapter.id, model)}.json`);
    // We don't know the model string until after the call, so cache by a stable
    // per-(clip,vendor) file and record the model inside.
    const stable = join(cacheDir, `${cacheKey(clip.meetingId, adapter.id, 'latest')}.json`);
    if (!refresh && existsSync(stable)) {
      results.push({
        vendor: adapter.id,
        status: 'cached',
        ...JSON.parse(readFileSync(stable, 'utf8')),
      });
      continue;
    }
    try {
      const out = await adapter.transcribe(clip.clipPath, { language: clip.language ?? undefined });
      const record = {
        transcript: out.transcript ?? '',
        turns: out.turns ?? [],
        model: out.model ?? adapter.id,
        costUsd: out.costUsd ?? null,
        latencyMs: out.latencyMs ?? null,
      };
      writeFileSync(stable, `${JSON.stringify(record, null, 2)}\n`);
      // also write a model-tagged copy for provenance
      writeFileSync(cacheFile(record.model), `${JSON.stringify(record, null, 2)}\n`);
      results.push({ vendor: adapter.id, status: 'ran', ...record });
    } catch (e) {
      results.push({ vendor: adapter.id, status: 'error', error: e.message });
    }
  }
  return results;
}

/** Score a clip's vendor outputs against a reference, if one exists. */
export function scoreClip(clip, vendorResults, reference) {
  if (!reference)
    return {
      meetingId: clip.meetingId,
      scored: false,
      vendors: vendorResults.map((r) => ({ vendor: r.vendor, status: r.status })),
    };
  const scored = vendorResults
    .filter((r) => r.status === 'ran' || r.status === 'cached')
    .map((r) => ({
      vendor: r.vendor,
      model: r.model,
      wer: reference.transcript != null ? wordErrorRate(reference.transcript, r.transcript) : null,
      cer:
        reference.transcript != null
          ? characterErrorRate(reference.transcript, r.transcript)
          : null,
      der: reference.turns != null ? diarizationErrorRate(reference.turns, r.turns).der : null,
      costUsd: r.costUsd,
      latencyMs: r.latencyMs,
    }));
  return { meetingId: clip.meetingId, scored: true, language: clip.language, vendors: scored };
}

/** Aggregate per-vendor means across scored clips (point estimates; the ML
 *  methodology adds bootstrap CIs before a winner is called). */
export function aggregate(clipScores) {
  const byVendor = new Map();
  for (const cs of clipScores) {
    if (!cs.scored) continue;
    for (const v of cs.vendors) {
      if (!byVendor.has(v.vendor)) byVendor.set(v.vendor, { wer: [], cer: [], der: [] });
      const b = byVendor.get(v.vendor);
      if (v.wer != null) b.wer.push(v.wer);
      if (v.cer != null) b.cer.push(v.cer);
      if (v.der != null) b.der.push(v.der);
    }
  }
  const mean = (a) => (a.length ? a.reduce((s, x) => s + x, 0) / a.length : null);
  return [...byVendor.entries()].map(([vendor, b]) => ({
    vendor,
    n: b.wer.length,
    meanWer: mean(b.wer),
    meanCer: mean(b.cer),
    meanDer: mean(b.der),
  }));
}

export function renderReport(agg, clipScores) {
  const scoredN = clipScores.filter((c) => c.scored).length;
  const pct = (x) => (x == null ? '—' : `${(x * 100).toFixed(1)}%`);
  const lines = [
    '# Transcription bakeoff (LUM-0056)',
    '',
    `Clips: ${clipScores.length} total, ${scoredN} scored against ground truth.`,
    '',
    '| Vendor | n | mean WER | mean CER | mean DER |',
    '|---|---|---|---|---|',
    ...agg
      .sort((a, b) => (a.meanWer ?? 1) - (b.meanWer ?? 1))
      .map(
        (r) =>
          `| ${r.vendor} | ${r.n} | ${pct(r.meanWer)} | ${pct(r.meanCer)} | ${pct(r.meanDer)} |`
      ),
    '',
    scoredN === 0
      ? '_No clips scored yet — run vendors (cache raw output), then label references/<meetingId>.json (transcript + turns), then re-run to score. Winner is called only with bootstrap CIs (see ML methodology)._'
      : '_Point estimates only. Do not call a winner without bootstrap confidence intervals and a per-language breakdown._',
    '',
  ];
  return lines.join('\n');
}

async function main() {
  const argv = process.argv.slice(2);
  const opt = { fixtures: '.qa-fixtures', out: null, fake: false, refresh: false };
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === '--fixtures') opt.fixtures = argv[++i];
    else if (argv[i] === '--out') opt.out = argv[++i];
    else if (argv[i] === '--fake') opt.fake = true;
    else if (argv[i] === '--refresh') opt.refresh = true;
  }
  const manifest = JSON.parse(readFileSync(join(opt.fixtures, 'manifest.json'), 'utf8'));
  const cacheDir = join(opt.fixtures, 'cache');
  mkdirSync(cacheDir, { recursive: true });
  const refDir = join(opt.fixtures, 'references');

  const adapters = opt.fake ? [new FakeVendorAdapter()] : realAdapters();
  const clipScores = [];
  for (const clip of manifest.clips) {
    if (!opt.fake && clip.consent !== true) {
      process.stderr.write(`  skip ${clip.meetingId}: consent not set to true\n`);
      clipScores.push({
        meetingId: clip.meetingId,
        scored: false,
        vendors: [{ vendor: '-', status: 'no-consent' }],
      });
      continue;
    }
    const vendorResults = await runClip(clip, adapters, cacheDir, { refresh: opt.refresh });
    const refPath = join(refDir, `${clip.meetingId}.json`);
    const reference = existsSync(refPath) ? JSON.parse(readFileSync(refPath, 'utf8')) : null;
    clipScores.push(scoreClip(clip, vendorResults, reference));
  }
  const report = renderReport(aggregate(clipScores), clipScores);
  if (opt.out) writeFileSync(opt.out, `${report}\n`);
  process.stdout.write(`${report}\n`);
}

if (import.meta.url === `file://${process.argv[1]}`) main();
