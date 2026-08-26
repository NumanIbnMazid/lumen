import assert from 'node:assert/strict';
import { existsSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  ENGINE,
  KNOWN_STRADDLE_LEAD_MS,
  MIN_GAP_MS,
  RATE,
  SAMPLES_PER_MS,
  STRADDLE_LEAD_MS,
  TURNS,
  applyFades,
  assignOffsets,
  buildFixture,
  ditherStream,
  parseWav,
  sha256Hex,
  silentSpans,
  solveTimeline,
  validate,
  voicedShare,
  writeWav,
} from './build-paused-meeting-fixture.mjs';

// ── WAV round trip ───────────────────────────────────────────────────────────

test('writeWav output survives parseWav byte-exactly', () => {
  const samples = Int16Array.from({ length: RATE }, (_, index) => ((index * 37) % 65_536) - 32_768);
  const parsed = parseWav(writeWav(samples));
  assert.equal(parsed.length, samples.length);
  assert.deepEqual(Array.from(parsed.subarray(0, 64)), Array.from(samples.subarray(0, 64)));
});

test('parseWav walks past metadata chunks instead of assuming fixed offsets', () => {
  // A LIST chunk between fmt and data, exactly the shape ffmpeg writes into
  // the committed excerpts.
  const samples = Int16Array.from([100, -100, 200, -200]);
  const clean = writeWav(samples);
  const list = Buffer.alloc(8 + 6);
  list.write('LIST', 0, 'ascii');
  list.writeUInt32LE(6, 4);
  const patched = Buffer.concat([clean.subarray(0, 36), list, clean.subarray(36)]);
  patched.writeUInt32LE(clean.readUInt32LE(4) + list.length, 4);
  assert.deepEqual(Array.from(parseWav(patched)), Array.from(samples));
});

test('parseWav refuses a non-16k or stereo file', () => {
  const wav = writeWav(Int16Array.from([1, 2, 3]));
  wav.writeUInt16LE(2, 22); // stereo
  assert.throws(() => parseWav(wav), /mono/);
});

// ── timeline solver ──────────────────────────────────────────────────────────

test('solveTimeline pins straddles to the context grid and never shrinks a gap', () => {
  const { placed } = solveTimeline(TURNS);
  for (const [index, turn] of placed.entries()) {
    if (index === 0) continue;
    assert.ok(
      turn.gapBeforeMs >= MIN_GAP_MS,
      `turn ${index} gap ${turn.gapBeforeMs} < ${MIN_GAP_MS}`
    );
    assert.ok(
      turn.gapBeforeMs > ENGINE.adjacencyHealGapMs,
      `turn ${index} gap ${turn.gapBeforeMs} not above the ${ENGINE.adjacencyHealGapMs} ms adjacency-heal bound`
    );
  }
  for (const turn of placed.filter((entry) => entry.straddle)) {
    const lead = turn.straddle === 'new' ? STRADDLE_LEAD_MS : KNOWN_STRADDLE_LEAD_MS;
    assert.equal(turn.contextBoundaryMs % ENGINE.contextAdvanceMs, 0);
    assert.equal(turn.contextBoundaryMs - turn.startMs, lead);
  }
});

test('solveTimeline is a pure function of its table', () => {
  const first = solveTimeline(TURNS);
  const second = solveTimeline(TURNS);
  assert.deepEqual(first, second);
});

// ── offsets ──────────────────────────────────────────────────────────────────

test('assignOffsets wraps before the cut and honours explicit pins', () => {
  const placed = [
    { index: 0, speaker: 'X', durMs: 6_000 },
    { index: 1, speaker: 'X', durMs: 3_000 }, // 6000+3000 > 8000: must wrap to 0
    { index: 2, speaker: 'X', durMs: 1_000, offsetMs: 5_500 },
  ];
  const cut = assignOffsets(placed, 8_000);
  assert.equal(cut[0].sourceOffsetMs, 0);
  assert.equal(cut[1].sourceOffsetMs, 0);
  assert.equal(cut[2].sourceOffsetMs, 5_500);
});

test('assignOffsets fails loudly when a pinned cut leaves the excerpt', () => {
  assert.throws(
    () => assignOffsets([{ index: 0, speaker: 'X', durMs: 3_000, offsetMs: 6_000 }], 8_000),
    /leaves the 8000 ms excerpt/
  );
});

// ── deterministic audio pieces ───────────────────────────────────────────────

test('ditherStream is fixed-seed deterministic and bounded to +/-2 LSB', () => {
  const take = (count) => {
    const stream = ditherStream();
    return Array.from({ length: count }, () => stream.next().value);
  };
  const first = take(1_000);
  assert.deepEqual(first, take(1_000));
  assert.ok(first.every((value) => value >= -2 && value <= 2));
  assert.ok(
    first.some((value) => value !== 0),
    'dither must not be digital silence'
  );
});

test('applyFades ramps both edges and keeps the middle intact', () => {
  const fade = 320; // 20 ms
  const samples = Int16Array.from({ length: 1_600 }, () => 10_000);
  const faded = applyFades(samples, fade);
  assert.equal(faded[0], 0);
  assert.equal(faded[faded.length - 1], 0);
  assert.ok(faded[fade / 2] < 10_000);
  assert.equal(faded[800], 10_000);
  assert.equal(faded.length, samples.length);
});

// ── measurement ──────────────────────────────────────────────────────────────

test('silentSpans finds a quiet gap between two loud spans', () => {
  const samples = new Int16Array(RATE * 3); // 3 s
  for (let index = 0; index < RATE; index++) samples[index] = 5_000;
  for (let index = RATE * 2; index < RATE * 3; index++) samples[index] = 5_000;
  const spans = silentSpans(samples);
  assert.equal(spans.length, 1);
  assert.equal(spans[0].startMs, 1_000);
  assert.equal(spans[0].endMs, 2_000);
});

test('voicedShare separates voice-level energy from dither', () => {
  const samples = new Int16Array(RATE);
  for (let index = 0; index < RATE / 2; index++) samples[index] = 3_000;
  for (let index = RATE / 2; index < RATE; index++) samples[index] = index % 2 === 0 ? 2 : -2;
  assert.ok(voicedShare(samples, 0, 500) > 0.95);
  assert.ok(voicedShare(samples, 500, 1_000) < 0.05);
});

// ── the fixture's own guarantees, end to end ────────────────────────────────
//
// These run against the committed CC BY 4.0 excerpts, which is what the build
// itself does; nothing is downloaded and nothing leaves the repo.

const sourceDir = resolve(
  dirname(fileURLToPath(import.meta.url)),
  '../../fixtures/audio/librispeech'
);
const sourcesPresent = existsSync(join(sourceDir, '1089.wav'));

test('the built fixture passes every one of its own guarantees', { skip: !sourcesPresent }, () => {
  const { turns, samples, totalMs } = buildFixture(sourceDir);
  const report = validate(turns, samples, totalMs);
  assert.ok(turns.length >= 24);
  for (const gap of report.gapReport) {
    assert.ok(
      gap.measuredSilenceMs >= 600,
      `gap at ${gap.fromMs} ms measured ${gap.measuredSilenceMs}`
    );
  }
  for (const speaker of ['C', 'D']) {
    assert.ok(report.perSpeaker[speaker].firstUtteranceMs < ENGINE.embedFloorMs);
    assert.ok(report.perSpeaker[speaker].speechMs > ENGINE.promotionSpeechMs);
    assert.ok(report.perSpeaker[speaker].embeddableFinals >= ENGINE.promotionFinals);
  }
});

test('two builds are byte-identical', { skip: !sourcesPresent }, () => {
  const first = buildFixture(sourceDir);
  const second = buildFixture(sourceDir);
  const bytes = (build) =>
    sha256Hex(
      Buffer.from(build.samples.buffer, build.samples.byteOffset, build.samples.byteLength)
    );
  assert.equal(bytes(first), bytes(second));
  assert.equal(first.totalMs, second.totalMs);
});

test('sample math stays integral: every turn lands on whole samples', () => {
  const { placed } = solveTimeline(TURNS);
  for (const turn of placed) {
    assert.equal((turn.startMs * SAMPLES_PER_MS) % 1, 0);
    assert.equal((turn.durMs * SAMPLES_PER_MS) % 1, 0);
  }
});
