#!/usr/bin/env node
// LUM-0056 — autonomous vendor comparison (no human labels).
//
// Runs every available vendor on the manifest's usable clips and ranks them on
// signals that need no ground truth:
//   - inter-vendor AGREEMENT: pairwise WER between the 4 transcripts. A vendor
//     with low mean pairwise WER is "central" (agrees with the consensus); a
//     lone outlier is either much better or much worse (flag for human ears).
//   - OBJECTIVE axes: latency, cost/hr (from a rate table), speaker-count, and
//     transcript length. These are facts, not opinions.
// This is a FIRST-PASS recommendation, explicitly NOT a human-verified verdict.
// The owner (who knows what was said) can read the side-by-side to confirm.
//
// Usage: node compare.mjs --fixtures .qa-fixtures [--limit N] [--out report.md]

import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { realAdapters } from './adapters.mjs';
import { wordErrorRate } from './metrics.mjs';
import { normalizeMultilingual } from './scorer.mjs';

// Rough $/audio-hour — VERIFY against real invoices; vendor pricing pages are
// dynamic and tier-dependent. Speechmatics Pro is "from $0.129/hr" (+50 free
// hrs/mo, 20% volume discount >500hr); the real-time-enhanced+diarization rate
// may be a bit higher but is nowhere near the old ~$1.04 tracker figure — so
// cost is NOT a big differentiator between these vendors.
const RATE = { soniox: 0.12, gladia: 0.25, elevenlabs: 0.22, speechmatics: 0.13 };

function costUsd(vendor, seconds) {
  const r = RATE[vendor];
  return r == null ? null : (r * seconds) / 3600;
}

async function runVendor(adapter, clip, cacheDir) {
  const cache = join(cacheDir, `${clip.meetingId}__${adapter.id}.json`);
  if (existsSync(cache))
    return { vendor: adapter.id, status: 'cached', ...JSON.parse(readFileSync(cache, 'utf8')) };
  try {
    const o = await adapter.transcribe(clip.clipPath, { language: clip.language ?? undefined });
    const rec = {
      transcript: o.transcript ?? '',
      turns: o.turns ?? [],
      model: o.model,
      latencyMs: o.latencyMs,
    };
    writeFileSync(cache, `${JSON.stringify(rec, null, 2)}\n`);
    return { vendor: adapter.id, status: 'ran', ...rec };
  } catch (e) {
    return { vendor: adapter.id, status: 'error', error: e.message };
  }
}

function pairwiseAgreement(results) {
  // returns { vendor -> meanPairwiseWer } over vendors that produced text
  const ok = results.filter((r) => r.transcript);
  const mean = {};
  for (const a of ok) {
    const others = ok.filter((b) => b.vendor !== a.vendor);
    if (!others.length) {
      mean[a.vendor] = null;
      continue;
    }
    const wers = others.map((b) => wordErrorRate(b.transcript, a.transcript));
    mean[a.vendor] = wers.reduce((s, x) => s + x, 0) / wers.length;
  }
  return mean;
}

function speakerCount(turns) {
  return new Set((turns ?? []).map((t) => t.speaker)).size;
}

async function main() {
  const argv = process.argv.slice(2);
  const opt = { fixtures: '.qa-fixtures', limit: Number.POSITIVE_INFINITY, out: null };
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === '--fixtures') opt.fixtures = argv[++i];
    else if (argv[i] === '--limit') opt.limit = Number(argv[++i]);
    else if (argv[i] === '--out') opt.out = argv[++i];
  }
  const manifest = JSON.parse(readFileSync(join(opt.fixtures, 'manifest.json'), 'utf8'));
  const clips = manifest.clips.filter((c) => !c.empty && c.clipPath).slice(0, opt.limit);
  const cacheDir = join(opt.fixtures, 'compare-cache');
  mkdirSync(cacheDir, { recursive: true });
  const adapters = realAdapters();

  const agg = {}; // vendor -> {central:[], latency:[], spk:[], len:[], errors:0, ran:0}
  const perClip = [];
  for (const clip of clips) {
    process.stderr.write(
      `clip ${clip.meetingId} (${clip.durationSec}s): running ${adapters.length} vendors...\n`
    );
    const results = await Promise.all(adapters.map((a) => runVendor(a, clip, cacheDir)));
    const central = pairwiseAgreement(results);
    for (const r of results) {
      let v = agg[r.vendor];
      if (!v) {
        v = { central: [], latency: [], spk: [], len: [], errors: 0, ran: 0 };
        agg[r.vendor] = v;
      }
      if (r.status === 'error') {
        v.errors += 1;
        continue;
      }
      v.ran += 1;
      if (central[r.vendor] != null) v.central.push(central[r.vendor]);
      if (r.latencyMs != null) v.latency.push(r.latencyMs);
      v.spk.push(speakerCount(r.turns));
      v.len.push(normalizeMultilingual(r.transcript).split(' ').filter(Boolean).length);
    }
    perClip.push({ clip, results, central });
  }

  const mean = (a) => (a.length ? a.reduce((s, x) => s + x, 0) / a.length : null);
  const secs = clips.reduce((s, c) => s + c.durationSec, 0);
  const rows = Object.entries(agg).map(([vendor, v]) => ({
    vendor,
    ran: v.ran,
    errors: v.errors,
    meanCentralWer: mean(v.central),
    meanLatencyMs: mean(v.latency),
    meanSpk: mean(v.spk),
    meanWords: mean(v.len),
    estCostPer90s: costUsd(vendor, 90),
  }));
  rows.sort((a, b) => (a.meanCentralWer ?? 1) - (b.meanCentralWer ?? 1));

  const pct = (x) => (x == null ? '—' : `${(x * 100).toFixed(1)}%`);
  const ms = (x) => (x == null ? '—' : `${Math.round(x)}ms`);
  const out = [
    '# Autonomous vendor comparison (LUM-0056, no human labels)',
    '',
    `${clips.length} clips (${Math.round(secs / 60)} min total). Ranked by agreement with consensus (lower = more central). NOT a human-verified verdict — a first-pass signal.`,
    '',
    '| Vendor | ran | err | mean central WER↓ | mean latency | mean speakers | mean words | est $/90s |',
    '|---|---|---|---|---|---|---|---|',
    ...rows.map(
      (r) =>
        `| ${r.vendor} | ${r.ran} | ${r.errors} | ${pct(r.meanCentralWer)} | ${ms(r.meanLatencyMs)} | ${r.meanSpk?.toFixed(1) ?? '—'} | ${Math.round(r.meanWords ?? 0)} | ${r.estCostPer90s != null ? `$${r.estCostPer90s.toFixed(4)}` : '—'} |`
    ),
    '',
    '**Read with care:** "central WER" measures agreement, not correctness — a vendor that disagrees with the other three could be the best or the worst. Cross-check the per-clip transcripts (owner knows the content). Speaker count is a diarization sanity signal (merging shows as too few).',
    '',
    '## Per-clip side-by-side',
    ...perClip.flatMap(({ clip, results }) => [
      '',
      `### ${clip.meetingId} (${clip.durationSec}s)`,
      ...results.map((r) =>
        r.status === 'error'
          ? `- **${r.vendor}**: ERROR ${r.error?.slice(0, 80)}`
          : `- **${r.vendor}** (${r.model}, ${speakerCount(r.turns)} spk): ${(r.transcript || '').slice(0, 180)}`
      ),
    ]),
    '',
  ].join('\n');
  if (opt.out) writeFileSync(opt.out, out);
  process.stdout.write(`${out}\n`);
}

main();
