#!/usr/bin/env node

import { readFileSync, writeFileSync } from 'node:fs';

const [input, output, startRaw, durationRaw] = process.argv.slice(2);
if (!input || !output || !startRaw || !durationRaw) {
  throw new Error(
    'usage: window-speaker-truth.mjs <input.json> <output.json> <start-sec> <duration-sec>'
  );
}

const start = Number(startRaw);
const duration = Number(durationRaw);
if (!Number.isFinite(start) || start < 0 || !Number.isFinite(duration) || duration <= 0) {
  throw new Error('window start/duration must be finite and non-negative');
}
const end = start + duration;
const intervals = JSON.parse(readFileSync(input, 'utf8'));
if (!Array.isArray(intervals)) throw new Error('speaker truth must be an array');

const windowed = intervals
  .filter(
    (interval) =>
      Number.isFinite(interval?.start) &&
      Number.isFinite(interval?.end) &&
      interval.end > start &&
      interval.start < end &&
      typeof interval.speaker === 'string'
  )
  .map((interval) => ({
    speaker: interval.speaker,
    start: Number(Math.max(0, interval.start - start).toFixed(3)),
    end: Number(Math.min(duration, interval.end - start).toFixed(3)),
  }))
  .filter((interval) => interval.end > interval.start);

writeFileSync(output, `${JSON.stringify(windowed, null, 2)}\n`);
