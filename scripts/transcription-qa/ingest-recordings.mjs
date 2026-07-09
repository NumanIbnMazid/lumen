#!/usr/bin/env node
// LUM-0056 — ingest the owner's encrypted recordings into bakeoff fixtures.
//
// Decrypts .wav.enc meeting recordings, probes them, optionally slices a short
// representative clip (long meetings are expensive to run through vendors and to
// label), and writes a manifest the bakeoff runner consumes. Decrypted audio is
// PRIVATE meeting data — it is written under a gitignored output dir and must
// never be committed.
//
// Usage:
//   node scripts/transcription-qa/ingest-recordings.mjs \
//     --src /Users/you/Workspace/Lumen-Recordings \
//     --out .qa-fixtures \
//     [--limit N] [--clip-seconds 180] [--clip-from middle|start] [--full]
//
// Then the owner fills language/speakerCount/consent per clip in the manifest,
// and labels ground truth (separate step).

import { spawnSync } from 'node:child_process';
import {
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { basename, join, resolve } from 'node:path';
import { homedir } from 'node:os';
import { decryptFile, loadKey } from './lib/decrypt.mjs';

function parseArgs(argv) {
  // 6-minute clips per the bakeoff methodology: long enough to exercise the
  // diarization merge defect, short enough to keep labeling cost sane.
  const args = { limit: Infinity, clipSeconds: 360, clipFrom: 'middle', full: false };
  for (let i = 0; i < argv.length; i += 1) {
    const a = argv[i];
    if (a === '--src') args.src = argv[++i];
    else if (a === '--out') args.out = argv[++i];
    else if (a === '--limit') args.limit = Number(argv[++i]);
    else if (a === '--clip-seconds') args.clipSeconds = Number(argv[++i]);
    else if (a === '--clip-from') args.clipFrom = argv[++i];
    else if (a === '--full') args.full = true;
  }
  return args;
}

function expandHome(p) {
  return p?.startsWith('~') ? resolve(homedir(), p.slice(1).replace(/^\//, '')) : resolve(p);
}

function ffprobe(path) {
  const r = spawnSync(
    'ffprobe',
    [
      '-v',
      'error',
      '-show_entries',
      'format=duration',
      '-show_entries',
      'stream=codec_name,sample_rate,channels',
      '-of',
      'json',
      path,
    ],
    { encoding: 'utf8' }
  );
  if (r.status !== 0) return null;
  try {
    const j = JSON.parse(r.stdout);
    const s = (j.streams || [])[0] || {};
    return {
      durationSec: Number(j.format?.duration ?? 0),
      codec: s.codec_name ?? null,
      sampleRate: Number(s.sample_rate ?? 0),
      channels: Number(s.channels ?? 0),
    };
  } catch {
    return null;
  }
}

// Detect near-silent / empty recordings (the owner flagged that some meetings
// have no audio). ffmpeg volumedetect reports mean/max volume in dBFS; a mean
// below ~-50 dB or a max below ~-35 dB is effectively silence.
function probeLoudness(wav) {
  const r = spawnSync(
    'ffmpeg',
    ['-v', 'info', '-hide_banner', '-i', wav, '-af', 'volumedetect', '-f', 'null', '-'],
    { encoding: 'utf8' }
  );
  const text = `${r.stderr ?? ''}`;
  const mean = text.match(/mean_volume:\s*(-?[\d.]+) dB/);
  const max = text.match(/max_volume:\s*(-?[\d.]+) dB/);
  const meanDb = mean ? Number(mean[1]) : null;
  const maxDb = max ? Number(max[1]) : null;
  const empty = meanDb == null || meanDb < -50 || (maxDb != null && maxDb < -35);
  return { meanDb, maxDb, empty };
}

function sliceClip(srcWav, outWav, startSec, seconds) {
  // 16kHz mono is what every STT vendor wants; downmix + resample while slicing.
  const r = spawnSync(
    'ffmpeg',
    [
      '-v',
      'error',
      '-y',
      '-ss',
      String(startSec),
      '-t',
      String(seconds),
      '-i',
      srcWav,
      '-ac',
      '1',
      '-ar',
      '16000',
      outWav,
    ],
    { encoding: 'utf8' }
  );
  return r.status === 0;
}

function findEnc(dir) {
  const stack = [dir];
  const out = [];
  while (stack.length) {
    const d = stack.pop();
    for (const name of readdirSync(d)) {
      const p = join(d, name);
      const st = statSync(p);
      if (st.isDirectory()) stack.push(p);
      else if (name.endsWith('.wav.enc')) out.push(p);
    }
  }
  return out;
}

function main() {
  const args = parseArgs(process.argv.slice(2));
  if (!args.src || !args.out) {
    process.stderr.write(
      'usage: ingest-recordings.mjs --src <dir> --out <dir> [--limit N] [--clip-seconds S] [--full]\n'
    );
    process.exit(1);
  }
  const src = expandHome(args.src);
  const out = expandHome(args.out);
  mkdirSync(out, { recursive: true });
  const rawDir = join(out, 'audio');
  mkdirSync(rawDir, { recursive: true });

  const key = loadKey();
  const encFiles = findEnc(src).sort();
  const selected = encFiles.slice(0, args.limit);
  process.stderr.write(
    `found ${encFiles.length} encrypted recordings; ingesting ${selected.length}\n`
  );

  // Resume support: decrypt + ffprobe + volumedetect are expensive on 70+
  // meetings, and an interrupted run previously lost all progress (the
  // manifest is only written at the end). Cache each meeting's probe result
  // incrementally and reuse it when the decrypted audio is already on disk.
  const cachePath = join(out, 'probe-cache.json');
  let probeCache = {};
  try {
    if (existsSync(cachePath)) probeCache = JSON.parse(readFileSync(cachePath, 'utf8'));
  } catch {
    probeCache = {};
  }
  const saveCache = () =>
    writeFileSync(cachePath, `${JSON.stringify(probeCache, null, 2)}\n`);

  const clips = [];
  for (const enc of selected) {
    const meetingId = basename(enc).replace(/\.wav\.enc$/, '');
    const decWav = join(rawDir, `${meetingId}.wav`);
    const cached = probeCache[meetingId];
    if (
      cached &&
      existsSync(decWav) &&
      (cached.clipPath == null || existsSync(cached.clipPath))
    ) {
      clips.push(cached);
      process.stderr.write(`  cached ${meetingId}\n`);
      continue;
    }
    try {
      if (!existsSync(decWav)) {
        const plain = decryptFile(enc, key);
        writeFileSync(decWav, plain);
      }
    } catch (e) {
      process.stderr.write(`  skip ${meetingId}: decrypt failed (${e.message})\n`);
      continue;
    }
    const meta = ffprobe(decWav) || { durationSec: 0 };
    const loud = probeLoudness(decWav);
    const MIN_USABLE_SEC = 30;
    const tooShort = meta.durationSec < MIN_USABLE_SEC;

    if (loud.empty || tooShort) {
      // No usable audio (silent or an aborted <30s session) — record why, but
      // don't slice or send it to vendors.
      const reason = loud.empty ? 'silent' : 'too-short';
      const entry = {
        meetingId,
        clipPath: null,
        sourceWav: decWav,
        durationSec: 0,
        sourceDurationSec: Math.round(meta.durationSec),
        meanVolumeDb: loud.meanDb,
        empty: true,
        emptyReason: reason,
        language: null,
        speakerCount: null,
        hasCodeSwitch: null,
        noisy: null,
        consent: false,
      };
      clips.push(entry);
      probeCache[meetingId] = entry;
      saveCache();
      process.stderr.write(
        `  EMPTY ${meetingId} (${Math.round(meta.durationSec)}s, mean ${loud.meanDb ?? '?'} dB, ${reason}) — skipped\n`
      );
      continue;
    }

    let clipPath = decWav;
    let clipSeconds = meta.durationSec;
    if (!args.full && meta.durationSec > args.clipSeconds) {
      const start =
        args.clipFrom === 'start' ? 0 : Math.max(0, meta.durationSec / 2 - args.clipSeconds / 2);
      const sliced = join(rawDir, `${meetingId}.clip.wav`);
      if (sliceClip(decWav, sliced, start, args.clipSeconds)) {
        clipPath = sliced;
        clipSeconds = args.clipSeconds;
      }
    }

    const entry = {
      meetingId,
      clipPath,
      sourceWav: decWav,
      durationSec: Math.round(clipSeconds),
      sourceDurationSec: Math.round(meta.durationSec),
      meanVolumeDb: loud.meanDb,
      empty: false,
      // Owner (or auto-detect / the vendor's own language tag) fills these:
      language: null, // "en" | "bn" | "en+bn" (code-switch)
      speakerCount: null,
      hasCodeSwitch: null,
      noisy: null,
      consent: null, // true once cleared to send to vendors
    };
    clips.push(entry);
    probeCache[meetingId] = entry;
    saveCache();
    process.stderr.write(
      `  ok ${meetingId} (${Math.round(meta.durationSec)}s src → ${Math.round(clipSeconds)}s clip, mean ${loud.meanDb ?? '?'} dB)\n`
    );
  }

  const emptyN = clips.filter((c) => c.empty).length;
  process.stderr.write(`\n${clips.length - emptyN} usable, ${emptyN} empty (no audio)\n`);

  const manifestPath = join(out, 'manifest.json');
  writeFileSync(
    manifestPath,
    `${JSON.stringify({ generatedFrom: src, clipSeconds: args.clipSeconds, clips }, null, 2)}\n`
  );
  process.stderr.write(`\nwrote ${clips.length} clips → ${manifestPath}\n`);
  process.stderr.write(
    'NEXT: fill language/speakerCount/consent per clip, then run the bakeoff.\n'
  );
}

main();
