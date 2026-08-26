#!/usr/bin/env node
// LUM-0234 — build the naturally paused, late-entering-speaker meeting fixture.
//
// WHY THIS EXISTS. The paid row-sequence legs
// (`transcription::live_vendor_session::{vendor}_row_sequence_never_rewrites_a_committed_row`)
// stream `fixture()` — the four pinned LibriSpeech readers back to back, 32 s,
// zero silence between turns. On that shape two of the three vendors cannot
// contain the event the legs exist to observe (LUM-0234, issue #295):
//
//   - ElevenLabs commits finals only on detected pauses. Continuous read speech
//     yields few rows and no speaker resolutions (measured: 18 rows, 0
//     resolutions), so `assert_capture_can_answer_the_question` correctly calls
//     the capture unable to answer anything. The runbook
//     (docs/guides/11-LIVE-DESKTOP-TESTING.md Part IV) already prescribes "a
//     separate naturally paused leg" for VAD-commit providers — this is that
//     leg's fixture.
//   - Soniox settles finals ~6 s behind continuous audio. The local acoustic
//     engine schedules contexts every DEFAULT_LOCAL_CONTEXT_ADVANCE_MS (4 s),
//     so on pauseless audio every row's speaker evidence has landed before the
//     row is drawn and no post-draw resolution can exist (measured: 11 rows, 0
//     resolutions on the reader fixture; 59 rows, 0 resolutions on the AMI
//     meeting window). Real inter-turn silence changes the regime: endpoint
//     detection closes finals shortly after each pause instead of ~6 s later,
//     which puts Soniox rows in the same fast-draw window where Speechmatics
//     produced 165 post-draw resolutions on AMI.
//
// WHAT THIS BUILDS. One fixture serving both vendors: a four-voice meeting cut
// from the committed, checksum-pinned CC BY 4.0 LibriSpeech excerpts
// (fixtures/audio/librispeech, see ATTRIBUTION.md), with
//
//   1. real silence (>= 800 ms) after every turn, so a VAD-commit provider
//      emits one final per turn (>= 27 turns -> >= 27 rows), and every gap is
//      wider than FINALIZE_ADJACENCY_GAP_MS (750 ms), so no row can inherit a
//      speaker through the stop-tail adjacency heal instead of earning one;
//   2. two late-entering speakers (C, D) whose first utterances are brief
//      (< 1200 ms = below MIN_TURN_SAMPLES, the 1.2 s embed floor) and land
//      400 ms before a 4 s context boundary: the head fragment is too short
//      for the completing context to name, the tail's covering context
//      completes ~3-4 s after the words, and a pause-commit row is drawn
//      ~1-2 s after the words — so the row must be drawn before its speaker
//      evidence can exist. Those speakers return later with three substantial
//      turns each (> 5000 ms total and >= 3 finals >= 1200 ms — the
//      MIN_CONFIRMED_LOCAL_SPEECH_MS / MIN_CONFIRMED_LOCAL_FINALS promotion
//      bar), so the evidence that finally names their early rows arrives tens
//      of seconds after those rows were drawn;
//   3. speech from t=200 ms, before the first 4 s context can have completed
//      (cold-start rows for fast-draw vendors);
//   4. a short-turn alternation block between already-known speakers, the
//      shape that produced Speechmatics' post-draw resolutions on AMI.
//
// The audio is assembled sample-exactly in integer arithmetic: explicit cut
// tables, 20 ms linear fades at every cut, and gap "silence" that is a fixed
// xorshift32 dither at +/-2 LSB (~-84 dBFS: far below the -55 dBFS embedder
// floor, but never literal digital zero, which the adverse fixtures reserve
// for dropout shapes). Two runs produce byte-identical WAV, truth, and
// manifest. The script refuses to write anything if a source checksum, a cut
// bound, a measured gap, a voiced-coverage floor, or a promotion-bar total
// fails.
//
// PRIVACY: public CC BY 4.0 corpus voices only. Anonymous reader slots A-D;
// no identity enrollment, no voice-library matching (registry boundary).
//
// Usage:
//   node scripts/transcription-qa/build-paused-meeting-fixture.mjs \
//     [--out .qa-fixtures/generated] [--dry-run]
//
// Outputs (under --out, default .qa-fixtures/generated):
//   paused-meeting-late-entry-v1.wav                 16 kHz mono PCM16
//   paused-meeting-late-entry-v1.speaker-truth.json  [{start,end,speaker}] s
//   paused-meeting-late-entry-v1.manifest.json       provenance + checksums
//
// Dependency-free (repo invariant: scripts and tests must not need install).

import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

// ── constants ────────────────────────────────────────────────────────────────

export const RATE = 16_000;
export const SAMPLES_PER_MS = RATE / 1000; // 16
export const FIXTURE_ID = 'paused-meeting-late-entry';
export const TRANSFORMATION_VERSION = 'paused-meeting-v1';

/// Engine constants this fixture is designed against. Asserted here as plain
/// numbers so a drift in the engine shows up as a loud manifest mismatch at the
/// next build rather than a silently mis-designed fixture.
/// Sources: apps/desktop/src-tauri/src/live_transcript_buffer.rs,
/// apps/desktop/src-tauri/src/speaker_engine/{embedder,segmentation}.rs.
export const ENGINE = Object.freeze({
  contextAdvanceMs: 4_000, // DEFAULT_LOCAL_CONTEXT_ADVANCE_MS
  embedFloorMs: 1_200, // MIN_TURN_SAMPLES (19_200) / 16
  adjacencyHealGapMs: 750, // FINALIZE_ADJACENCY_GAP_MS
  promotionSpeechMs: 5_000, // MIN_CONFIRMED_LOCAL_SPEECH_MS
  promotionFinals: 3, // MIN_CONFIRMED_LOCAL_FINALS
  sustainedSpeechMs: 8_000, // MIN_SUSTAINED_LOCAL_SPEECH_MS
});

/// Every gap must beat both the ElevenLabs VAD-commit ask from the runbook
/// (>= 600 ms) and the adjacency-heal bound (750 ms), with margin.
export const MIN_GAP_MS = 800;
/// A straddling first utterance puts this much voice before the context
/// boundary: long enough for a VAD to hear speech, far too short for the
/// completing context to embed (embed recovery reaches down to ~1 s).
export const STRADDLE_LEAD_MS = 400;
/// Known-speaker straddles use a longer head so the two shapes stay distinct.
export const KNOWN_STRADDLE_LEAD_MS = 700;
export const LEAD_PAD_MS = 200;
export const TAIL_PAD_MS = 600;
export const FADE_MS = 20;
/// Cost ceiling: stay under the 120 s meeting legs.
export const MAX_TOTAL_MS = 115_000;

/// The four pinned readers, exactly the der-meeting-turn-benchmark voices.
/// Checksums are the committed fixtures/audio/librispeech/manifest.tsv pins.
export const SPEAKERS = Object.freeze({
  A: {
    file: '1089.wav',
    sha256: '91f6e52902fd6448a5ff1516e24c076847a445e041d1a4301f7dbec092b425c5',
  },
  B: {
    file: '1188.wav',
    sha256: 'f515999c50c7681a38ff592cb2378c1450b23ce44a3eb1e8fdfc05f49029f8d8',
  },
  C: {
    file: '121.wav',
    sha256: 'bee00d291f78865ff29c60ad0cb33ffc14d274d186fe4738ceb851a926736468',
  },
  D: {
    file: '1221.wav',
    sha256: '9b46b4b276e758fb5982ea9b1dfa901ce9c1843bdcb2d09ab7519e05deaa2ee6',
  },
});

// ── the meeting shape ────────────────────────────────────────────────────────
//
// A fixed table, not a random draw: a fixture that changes between runs cannot
// show whether a change helped (der-meeting-turn-benchmark.sh, same rule).
//
// role legend (recorded into the manifest so a paid-run report can name which
// generator produced each observed event):
//   cold-start        speech before the first 4 s context completes
//   entrance-straddle a NEW voice's sub-floor first utterance, 400 ms before
//                     a context boundary — the guaranteed late-evidence rows
//   builder           substantial turn accumulating the promotion bar
//   short-known       brief turn by an established speaker (immediate-
//                     attribution shape, LUM-0192 step 2)
//   known-straddle    short-known placed 700 ms before a boundary
//   closer            final turn before the tail pad
//
// `straddle: 'new' | 'known'` pins the turn's start to
// (k * contextAdvanceMs - lead); the preceding gap stretches to reach it and
// the solver asserts it never shrinks below MIN_GAP_MS.
//
// `offsetMs` pins the cut's start inside the 8 s source excerpt. Short turns
// carry explicit offsets chosen from a measured voiced-energy map of each
// excerpt, because the rolling default can land a 1 s "utterance" on a
// reader's breath pause — the voiced-coverage gate below fails the build when
// that happens. Turns without one continue rolling from the previous cut.
export const TURNS = Object.freeze([
  { speaker: 'A', durMs: 1_500, role: 'cold-start', offsetMs: 4_300 },
  { speaker: 'B', durMs: 1_400, role: 'entrance-straddle', straddle: 'new', offsetMs: 4_300 },
  { speaker: 'A', durMs: 6_200, role: 'builder' },
  { speaker: 'B', durMs: 6_000, role: 'builder' },
  { speaker: 'A', durMs: 3_200, role: 'builder' },
  { speaker: 'B', durMs: 3_400, role: 'builder' },
  { speaker: 'D', durMs: 1_000, role: 'entrance-straddle', straddle: 'new', offsetMs: 1_600 },
  { speaker: 'A', durMs: 2_600, role: 'builder' },
  { speaker: 'D', durMs: 1_100, role: 'entrance-straddle', straddle: 'new' },
  { speaker: 'B', durMs: 2_800, role: 'builder' },
  { speaker: 'C', durMs: 1_050, role: 'entrance-straddle', straddle: 'new', offsetMs: 850 },
  { speaker: 'A', durMs: 1_300, role: 'short-known' },
  { speaker: 'C', durMs: 5_600, role: 'builder' },
  { speaker: 'B', durMs: 1_300, role: 'short-known', offsetMs: 4_600 },
  { speaker: 'C', durMs: 3_600, role: 'builder' },
  { speaker: 'D', durMs: 5_200, role: 'builder' },
  { speaker: 'A', durMs: 1_400, role: 'short-known', offsetMs: 2_000 },
  { speaker: 'D', durMs: 4_300, role: 'builder' },
  { speaker: 'B', durMs: 1_350, role: 'short-known', offsetMs: 750 },
  { speaker: 'D', durMs: 3_400, role: 'builder' },
  { speaker: 'A', durMs: 1_250, role: 'short-known' },
  { speaker: 'B', durMs: 1_300, role: 'known-straddle', straddle: 'known', offsetMs: 3_800 },
  { speaker: 'A', durMs: 1_200, role: 'short-known' },
  { speaker: 'C', durMs: 1_500, role: 'short-known', offsetMs: 4_300 },
  { speaker: 'D', durMs: 1_200, role: 'known-straddle', straddle: 'known', offsetMs: 5_000 },
  { speaker: 'B', durMs: 4_600, role: 'builder' },
  { speaker: 'A', durMs: 1_800, role: 'closer' },
]);

// ── WAV I/O ──────────────────────────────────────────────────────────────────

/// Minimal RIFF chunk walker. The committed excerpts carry an ffmpeg LIST
/// chunk between `fmt ` and `data`, so fixed offsets would read metadata as
/// audio; walk the chunks instead.
export function parseWav(buffer) {
  if (buffer.length < 12 || buffer.toString('ascii', 0, 4) !== 'RIFF') {
    throw new Error('not a RIFF file');
  }
  if (buffer.toString('ascii', 8, 12) !== 'WAVE') throw new Error('not a WAVE file');
  let offset = 12;
  let format = null;
  let data = null;
  while (offset + 8 <= buffer.length) {
    const id = buffer.toString('ascii', offset, offset + 4);
    const size = buffer.readUInt32LE(offset + 4);
    const body = offset + 8;
    if (id === 'fmt ') {
      format = {
        audioFormat: buffer.readUInt16LE(body),
        channels: buffer.readUInt16LE(body + 2),
        sampleRate: buffer.readUInt32LE(body + 4),
        bitsPerSample: buffer.readUInt16LE(body + 14),
      };
    } else if (id === 'data') {
      data = buffer.subarray(body, body + size);
    }
    offset = body + size + (size % 2); // chunks are word-aligned
  }
  if (!format || !data) throw new Error('missing fmt or data chunk');
  if (
    format.audioFormat !== 1 ||
    format.channels !== 1 ||
    format.sampleRate !== RATE ||
    format.bitsPerSample !== 16
  ) {
    throw new Error(
      `expected mono ${RATE} Hz PCM16, found format=${format.audioFormat} ` +
        `channels=${format.channels} rate=${format.sampleRate} bits=${format.bitsPerSample}`
    );
  }
  const samples = new Int16Array(data.length / 2);
  for (let index = 0; index < samples.length; index++) {
    samples[index] = data.readInt16LE(index * 2);
  }
  return samples;
}

/// Canonical 44-byte header, no metadata chunks: byte-identical across runs
/// and across machines.
export function writeWav(samples) {
  const dataBytes = samples.length * 2;
  const buffer = Buffer.alloc(44 + dataBytes);
  buffer.write('RIFF', 0, 'ascii');
  buffer.writeUInt32LE(36 + dataBytes, 4);
  buffer.write('WAVE', 8, 'ascii');
  buffer.write('fmt ', 12, 'ascii');
  buffer.writeUInt32LE(16, 16);
  buffer.writeUInt16LE(1, 20); // PCM
  buffer.writeUInt16LE(1, 22); // mono
  buffer.writeUInt32LE(RATE, 24);
  buffer.writeUInt32LE(RATE * 2, 28); // byte rate
  buffer.writeUInt16LE(2, 32); // block align
  buffer.writeUInt16LE(16, 34);
  buffer.write('data', 36, 'ascii');
  buffer.writeUInt32LE(dataBytes, 40);
  for (let index = 0; index < samples.length; index++) {
    buffer.writeInt16LE(samples[index], 44 + index * 2);
  }
  return buffer;
}

// ── deterministic pieces ─────────────────────────────────────────────────────

/// Fixed-seed xorshift32. The gap "silence" must be nonzero (digital zero is
/// the adverse fixtures' dropout shape) but far below the -55 dBFS embedder
/// floor; +/-2 LSB is ~-84 dBFS.
export function* ditherStream(seed = 0x4c554d31) {
  let state = seed >>> 0;
  for (;;) {
    state ^= state << 13;
    state >>>= 0;
    state ^= state >> 17;
    state ^= state << 5;
    state >>>= 0;
    yield (state % 5) - 2; // -2..2
  }
}

/// 20 ms linear fade at both edges of a cut, in exact double arithmetic
/// (values <= 32767 * 320 stay exact in IEEE doubles, so every platform
/// rounds identically).
export function applyFades(samples, fadeSamples = FADE_MS * SAMPLES_PER_MS) {
  const out = Int16Array.from(samples);
  const span = Math.min(fadeSamples, out.length);
  for (let index = 0; index < span; index++) {
    out[index] = Math.round((out[index] * index) / fadeSamples);
    const tail = out.length - 1 - index;
    out[tail] = Math.round((out[tail] * index) / fadeSamples);
  }
  return out;
}

// ── timeline solver ──────────────────────────────────────────────────────────

/// Place every turn on the audio clock. Straddling turns start exactly
/// `lead` ms before the next reachable multiple of the context advance; the
/// gap before them stretches (never shrinks) to get there.
export function solveTimeline(turns, options = {}) {
  const {
    leadPadMs = LEAD_PAD_MS,
    minGapMs = MIN_GAP_MS,
    boundaryMs = ENGINE.contextAdvanceMs,
    straddleLeadMs = STRADDLE_LEAD_MS,
    knownStraddleLeadMs = KNOWN_STRADDLE_LEAD_MS,
  } = options;
  const placed = [];
  let clock = leadPadMs;
  for (const [index, turn] of turns.entries()) {
    let start = index === 0 ? clock : clock + minGapMs;
    let boundary = null;
    if (turn.straddle) {
      const lead = turn.straddle === 'new' ? straddleLeadMs : knownStraddleLeadMs;
      boundary = boundaryMs * Math.ceil((start + lead) / boundaryMs);
      start = boundary - lead;
      if (index > 0 && start - clock < minGapMs) {
        throw new Error(`turn ${index} straddle shrank its gap below ${minGapMs} ms`);
      }
    }
    placed.push({
      ...turn,
      index,
      startMs: start,
      endMs: start + turn.durMs,
      gapBeforeMs: index === 0 ? start : start - clock,
      contextBoundaryMs: boundary,
    });
    clock = start + turn.durMs;
  }
  return { placed, totalSpeechEndMs: clock };
}

/// Per-speaker source offsets: an explicit `offsetMs` wins; otherwise rolling,
/// wrapping BEFORE the cut (the der-meeting rule — deciding the next offset
/// from the current turn's length silently asks for audio past the excerpt end
/// and drifts every later boundary).
export function assignOffsets(placed, excerptMs) {
  const offsets = {};
  return placed.map((turn) => {
    if (turn.durMs > excerptMs) {
      throw new Error(
        `turn ${turn.index} asks for ${turn.durMs} ms but the excerpt is ${excerptMs} ms`
      );
    }
    let offset = turn.offsetMs ?? offsets[turn.speaker] ?? 0;
    if (offset + turn.durMs > excerptMs) {
      if (turn.offsetMs !== undefined) {
        throw new Error(
          `turn ${turn.index} pins offset ${turn.offsetMs} ms but ${turn.durMs} ms from there leaves the ${excerptMs} ms excerpt`
        );
      }
      offset = 0;
    }
    offsets[turn.speaker] = offset + turn.durMs;
    return { ...turn, sourceOffsetMs: offset };
  });
}

// ── measurement (the audio must prove the plan) ──────────────────────────────

/// Peak-based silence profile over fixed windows. Dither at +/-2 LSB is far
/// below the 16 LSB (~-66 dBFS) bar; any real voice is far above it.
export function silentSpans(samples, windowMs = 20, peakFloor = 16) {
  const window = windowMs * SAMPLES_PER_MS;
  const spans = [];
  let runStart = null;
  const windows = Math.floor(samples.length / window);
  for (let index = 0; index < windows; index++) {
    let peak = 0;
    for (let sample = index * window; sample < (index + 1) * window; sample++) {
      const magnitude = Math.abs(samples[sample]);
      if (magnitude > peak) peak = magnitude;
    }
    const silent = peak <= peakFloor;
    if (silent && runStart === null) runStart = index * windowMs;
    if (!silent && runStart !== null) {
      spans.push({ startMs: runStart, endMs: index * windowMs });
      runStart = null;
    }
  }
  if (runStart !== null) spans.push({ startMs: runStart, endMs: windows * windowMs });
  return spans;
}

/// Share of a span whose 20 ms windows carry voice-level energy (RMS above
/// ~-45 dBFS). Guards against a cut landing on a reader's breath pause and
/// shipping a "1 s utterance" that is mostly air.
export function voicedShare(samples, startMs, endMs, windowMs = 20) {
  const window = windowMs * SAMPLES_PER_MS;
  const from = startMs * SAMPLES_PER_MS;
  const to = Math.min(endMs * SAMPLES_PER_MS, samples.length);
  const rmsFloor = 32_768 * 10 ** (-45 / 20); // ~184
  let voiced = 0;
  let total = 0;
  for (let start = from; start + window <= to; start += window) {
    let energy = 0;
    for (let sample = start; sample < start + window; sample++) {
      energy += samples[sample] * samples[sample];
    }
    const rms = Math.sqrt(energy / window);
    total += 1;
    if (rms >= rmsFloor) voiced += 1;
  }
  return total === 0 ? 0 : voiced / total;
}

export function sha256Hex(buffer) {
  return createHash('sha256').update(buffer).digest('hex');
}

// ── build ────────────────────────────────────────────────────────────────────

export function buildFixture(sourceDir) {
  const sources = {};
  for (const [label, spec] of Object.entries(SPEAKERS)) {
    const path = join(sourceDir, spec.file);
    const bytes = readFileSync(path);
    const digest = sha256Hex(bytes);
    if (digest !== spec.sha256) {
      throw new Error(
        `speaker ${label} checksum mismatch (${spec.file}): expected ${spec.sha256}, found ${digest}. A drifting source is a drifting measurement; refusing to build.`
      );
    }
    sources[label] = parseWav(bytes);
  }
  const excerptMs = Math.min(...Object.values(sources).map((s) => s.length / SAMPLES_PER_MS));

  const { placed } = solveTimeline(TURNS);
  const turns = assignOffsets(placed, excerptMs);
  const totalMs = turns[turns.length - 1].endMs + TAIL_PAD_MS;
  if (totalMs > MAX_TOTAL_MS) {
    throw new Error(`fixture is ${totalMs} ms, above the ${MAX_TOTAL_MS} ms cost ceiling`);
  }

  const samples = new Int16Array(totalMs * SAMPLES_PER_MS);
  const dither = ditherStream();
  for (let index = 0; index < samples.length; index++) {
    samples[index] = dither.next().value;
  }
  for (const turn of turns) {
    const source = sources[turn.speaker];
    const from = turn.sourceOffsetMs * SAMPLES_PER_MS;
    const cut = applyFades(source.subarray(from, from + turn.durMs * SAMPLES_PER_MS));
    samples.set(cut, turn.startMs * SAMPLES_PER_MS);
  }
  return { turns, samples, totalMs, excerptMs };
}

/// Everything the build must prove about the audio it just wrote. Returns the
/// report; throws on any violated guarantee.
export function validate(turns, samples, totalMs) {
  const failures = [];
  const spans = silentSpans(samples);
  const gapReport = [];
  for (const [index, turn] of turns.entries()) {
    if (index === 0) continue;
    const previous = turns[index - 1];
    const gap = { fromMs: previous.endMs, toMs: turn.startMs, plannedMs: turn.gapBeforeMs };
    // the measured silent span must cover the planned gap's core
    const covering = spans.find(
      (span) => span.startMs <= gap.fromMs + 40 && span.endMs >= gap.toMs - 40
    );
    const measuredMs = covering ? covering.endMs - covering.startMs : 0;
    gapReport.push({ ...gap, measuredSilenceMs: measuredMs });
    if (turn.gapBeforeMs < MIN_GAP_MS) {
      failures.push(`gap before turn ${index} is ${turn.gapBeforeMs} ms (< ${MIN_GAP_MS})`);
    }
    if (measuredMs < 600) {
      failures.push(
        `measured silence before turn ${index} is ${measuredMs} ms (< 600 ms VAD-commit floor)`
      );
    }
  }

  const shortTurnReport = [];
  for (const turn of turns) {
    const share = voicedShare(samples, turn.startMs, turn.endMs);
    if (turn.durMs < 2_000)
      shortTurnReport.push({
        index: turn.index,
        speaker: turn.speaker,
        durMs: turn.durMs,
        voicedShare: Number(share.toFixed(3)),
      });
    if (turn.durMs < 2_000 && share < 0.55) {
      failures.push(
        `turn ${turn.index} (${turn.speaker}, ${turn.durMs} ms) is only ${(share * 100).toFixed(0)}% voiced — the cut landed on a breath pause; move its source offset`
      );
    }
  }

  const perSpeaker = {};
  for (const turn of turns) {
    perSpeaker[turn.speaker] ??= {
      speechMs: 0,
      turns: 0,
      embeddableFinals: 0,
      firstUtteranceMs: null,
      entranceStraddles: 0,
    };
    const entry = perSpeaker[turn.speaker];
    entry.speechMs += turn.durMs;
    entry.turns += 1;
    if (turn.durMs >= ENGINE.embedFloorMs) entry.embeddableFinals += 1;
    if (entry.firstUtteranceMs === null) entry.firstUtteranceMs = turn.durMs;
    if (turn.role === 'entrance-straddle') entry.entranceStraddles += 1;
  }
  for (const [speaker, entry] of Object.entries(perSpeaker)) {
    if (
      entry.speechMs <= ENGINE.promotionSpeechMs ||
      entry.embeddableFinals < ENGINE.promotionFinals
    ) {
      failures.push(
        `speaker ${speaker} has ${entry.speechMs} ms across ${entry.embeddableFinals} embeddable finals — ` +
          `below the ${ENGINE.promotionSpeechMs} ms / ${ENGINE.promotionFinals}-final promotion bar, so its early rows could never resolve`
      );
    }
  }
  for (const speaker of ['C', 'D']) {
    const entry = perSpeaker[speaker];
    if (!entry || entry.firstUtteranceMs >= ENGINE.embedFloorMs) {
      failures.push(
        `late entrant ${speaker} must open below the ${ENGINE.embedFloorMs} ms embed floor ` +
          `(found ${entry?.firstUtteranceMs} ms) or its first row may be attributed at draw`
      );
    }
    if (!entry || entry.entranceStraddles === 0) {
      failures.push(`late entrant ${speaker} has no entrance-straddle turn`);
    }
  }
  for (const turn of turns) {
    if (turn.straddle && turn.contextBoundaryMs !== null) {
      const lead = turn.straddle === 'new' ? STRADDLE_LEAD_MS : KNOWN_STRADDLE_LEAD_MS;
      if (turn.contextBoundaryMs - turn.startMs !== lead) {
        failures.push(`turn ${turn.index} does not straddle its boundary at ${lead} ms lead`);
      }
      if (turn.contextBoundaryMs % ENGINE.contextAdvanceMs !== 0) {
        failures.push(`turn ${turn.index} boundary ${turn.contextBoundaryMs} is off-grid`);
      }
    }
  }
  if (turns.length < 24)
    failures.push(`only ${turns.length} turns; the row-count guarantee wants >= 24`);
  if (turns[0].startMs !== LEAD_PAD_MS) failures.push('first turn must start at the lead pad');
  if (samples.length !== totalMs * SAMPLES_PER_MS)
    failures.push('sample count drifted from the plan');

  if (failures.length > 0) {
    throw new Error(`fixture failed its own guarantees:\n  - ${failures.join('\n  - ')}`);
  }
  return { gapReport, shortTurnReport, perSpeaker };
}

// ── main ─────────────────────────────────────────────────────────────────────

function main(argv) {
  const args = argv.slice(2);
  let outDir = '.qa-fixtures/generated';
  let dryRun = false;
  for (let index = 0; index < args.length; index++) {
    if (args[index] === '--out') outDir = args[++index];
    else if (args[index] === '--dry-run') dryRun = true;
    else throw new Error(`unknown argument ${args[index]} (accepted: --out DIR, --dry-run)`);
  }
  const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  const sourceDir = join(repoRoot, 'fixtures/audio/librispeech');
  const outRoot = resolve(repoRoot, outDir);

  const { turns, samples, totalMs, excerptMs } = buildFixture(sourceDir);
  const report = validate(turns, samples, totalMs);

  const wav = writeWav(samples);
  const pcmBytes = Buffer.from(samples.buffer, samples.byteOffset, samples.byteLength);
  const truth = turns.map((turn) => ({
    start: turn.startMs / 1000,
    end: turn.endMs / 1000,
    speaker: turn.speaker,
  }));
  const manifest = {
    registry_id: FIXTURE_ID,
    transformation_version: TRANSFORMATION_VERSION,
    ticket: 'LUM-0234',
    built_from: Object.fromEntries(
      Object.entries(SPEAKERS).map(([label, spec]) => [
        label,
        { file: `fixtures/audio/librispeech/${spec.file}`, sha256: spec.sha256 },
      ])
    ),
    source_manifest: 'fixtures/audio/librispeech/manifest.tsv',
    license: 'CC BY 4.0 (LibriSpeech test-clean, see fixtures/audio/librispeech/ATTRIBUTION.md)',
    sample_rate_hz: RATE,
    duration_ms: totalMs,
    samples: samples.length,
    engine_constants_designed_against: ENGINE,
    min_gap_ms: MIN_GAP_MS,
    straddle_lead_ms: { new: STRADDLE_LEAD_MS, known: KNOWN_STRADDLE_LEAD_MS },
    turns: turns.map((turn) => ({
      index: turn.index,
      speaker: turn.speaker,
      role: turn.role,
      start_ms: turn.startMs,
      end_ms: turn.endMs,
      gap_before_ms: turn.gapBeforeMs,
      source_offset_ms: turn.sourceOffsetMs,
      context_boundary_ms: turn.contextBoundaryMs,
    })),
    validation: report,
    checksums: {
      wav_sha256: sha256Hex(wav),
      pcm_sha256: sha256Hex(pcmBytes),
    },
  };

  console.log(`=== ${FIXTURE_ID} (${TRANSFORMATION_VERSION}) ===`);
  console.log(
    `${turns.length} turns, 4 speakers, ${(totalMs / 1000).toFixed(3)} s, ` +
      `${samples.length} samples @ ${RATE} Hz (source excerpts: ${excerptMs} ms each)`
  );
  console.log('\nper-speaker promotion-bar check (bar: >5000 ms and >=3 finals >=1200 ms):');
  for (const [speaker, entry] of Object.entries(report.perSpeaker)) {
    console.log(
      `  ${speaker}: ${entry.speechMs} ms over ${entry.turns} turns, ${entry.embeddableFinals} embeddable finals, first utterance ${entry.firstUtteranceMs} ms${entry.entranceStraddles ? `, ${entry.entranceStraddles} entrance straddle(s)` : ''}`
    );
  }
  console.log('\ninter-turn gaps (planned vs measured silence; every one must be >=600 ms):');
  for (const gap of report.gapReport) {
    console.log(
      `  ${(gap.fromMs / 1000).toFixed(3)}-${(gap.toMs / 1000).toFixed(3)} s planned=${gap.plannedMs} ms measured=${gap.measuredSilenceMs} ms`
    );
  }
  console.log('\nshort turns (<2 s) voiced coverage:');
  for (const entry of report.shortTurnReport) {
    console.log(
      `  turn ${entry.index} (${entry.speaker}, ${entry.durMs} ms): ${(entry.voicedShare * 100).toFixed(0)}% voiced`
    );
  }
  console.log('\ncontext-boundary straddles (4 s grid):');
  for (const turn of turns.filter((entry) => entry.straddle)) {
    console.log(
      `  turn ${turn.index} (${turn.speaker}, ${turn.role}): starts ${turn.contextBoundaryMs - turn.startMs} ms before the ${turn.contextBoundaryMs / 1000} s boundary`
    );
  }

  if (dryRun) {
    console.log('\n--dry-run: nothing written');
    return;
  }
  mkdirSync(outRoot, { recursive: true });
  const wavPath = join(outRoot, `${FIXTURE_ID}-v1.wav`);
  const truthPath = join(outRoot, `${FIXTURE_ID}-v1.speaker-truth.json`);
  const manifestPath = join(outRoot, `${FIXTURE_ID}-v1.manifest.json`);
  writeFileSync(wavPath, wav);
  writeFileSync(truthPath, `${JSON.stringify(truth, null, 2)}\n`);
  writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`);
  console.log(`\nwrote ${wavPath}`);
  console.log(`wrote ${truthPath}`);
  console.log(`wrote ${manifestPath}`);
  console.log(`wav sha256: ${manifest.checksums.wav_sha256}`);
  console.log(`pcm sha256: ${manifest.checksums.pcm_sha256}`);
}

const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) main(process.argv);
