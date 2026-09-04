#!/usr/bin/env node
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const RATE = 16000;
export const VOICES = { A: 'Samantha', B: 'Daniel', C: 'Karen', D: 'Moira', E: 'Tessa' };
const ENROLLMENT =
  'This separate recording introduces a synthetic test voice. The garden contains several trees beside a narrow path. On a quiet afternoon we can examine the leaves and describe their different shapes. A small wooden table stands near the entrance. These sentences are reserved for enrollment and never appear in the evaluation meeting.';
const SCRIPT = [
  [
    'A',
    'We need to arrange the delivery before the end of the week. Please check the proposed schedule.',
  ],
  [
    'B',
    'The first package can leave on Tuesday morning. The second package needs another inspection.',
  ],
  ['A', 'That works for the smaller order. We should keep the remaining items in the warehouse.'],
  ['C', 'Yes.'],
  [
    'B',
    'There is enough room for those boxes near the loading entrance. I will mark the space today.',
  ],
  [
    'C',
    'I checked the inventory this morning. Everything on the list is available except the blue containers.',
  ],
  ['D', 'That is correct.'],
  [
    'A',
    'Then use the green containers for now. We can replace them after the next shipment arrives.',
  ],
  [
    'D',
    'The customer already approved that alternative. Please include the updated packing list with each delivery.',
  ],
  ['B', 'I understand.'],
  ['C', 'One moment.'],
  ['A', 'Go ahead.'],
  [
    'C',
    'The labels must show the destination clearly. The previous labels had an incorrect postal code.',
  ],
  [
    'E',
    'I have a separate question about the return journey. Is the vehicle coming back on Wednesday?',
  ],
  ['D', 'It returns on Thursday instead. We adjusted that date after the final route review.'],
  ['B', 'Correct.'],
  [
    'A',
    'Please send the revised dates to the team after this call. We can confirm the final quantities tomorrow.',
  ],
  ['E', 'Thank you.'],
  [
    'C',
    'I will check the quantities against the order and report any difference before the afternoon review.',
  ],
  [
    'D',
    'The plan is clear. We have the containers, labels, and transport schedule ready for the next step.',
  ],
];
const SHORT_SCRIPT = [
  ['A', 'We can confirm that today.'],
  ['B', 'Please check the list again.'],
  SCRIPT[0],
  SCRIPT[1],
  ['C', 'I will send it tomorrow.'],
  ['D', 'That is the revised date.'],
  SCRIPT[5],
  SCRIPT[8],
  ['E', 'I have one more question.'],
  SCRIPT[13],
  ['A', 'The package is ready to leave.'],
  ['C', 'Please include the new labels.'],
  ['B', 'We have enough time for that.'],
  ['D', 'The driver will return tomorrow.'],
  ['E', 'Thank you for checking the schedule.'],
];

export function fixtureCase(name) {
  if (name === 'standard') return { id: 'synthetic-held-out-v1', script: SCRIPT };
  if (name === 'short') return { id: 'synthetic-held-out-short-v1', script: SHORT_SCRIPT };
  throw new Error('Fixture case must be standard or short');
}
export const hash = (bytes) => createHash('sha256').update(bytes).digest('hex');

export function wav(pcm) {
  if (pcm.length % 2) throw new Error('PCM16 must contain whole samples');
  const header = Buffer.alloc(44);
  header.write('RIFF');
  header.writeUInt32LE(pcm.length + 36, 4);
  header.write('WAVEfmt ', 8);
  header.writeUInt32LE(16, 16);
  header.writeUInt16LE(1, 20);
  header.writeUInt16LE(1, 22);
  header.writeUInt32LE(RATE, 24);
  header.writeUInt32LE(RATE * 2, 28);
  header.writeUInt16LE(2, 32);
  header.writeUInt16LE(16, 34);
  header.write('data', 36);
  header.writeUInt32LE(pcm.length, 40);
  return Buffer.concat([header, pcm]);
}

// Remove only leading/trailing digital quiet. Internal pauses remain intact.
export function trimEdges(pcm, threshold = 100) {
  let start = 0;
  let end = pcm.length / 2;
  while (start < end && Math.abs(pcm.readInt16LE(start * 2)) < threshold) start++;
  while (end > start && Math.abs(pcm.readInt16LE((end - 1) * 2)) < threshold) end--;
  if (start === end) throw new Error('Synthesized clip contains no speech');
  return { pcm: pcm.subarray(start * 2, end * 2), sourceStart: start, sourceEnd: end };
}

export function assemble(clips, gapsMs = [800, 200, 0, 1000]) {
  const chunks = [];
  const turns = [];
  let cursor = RATE / 5;
  chunks.push(Buffer.alloc(cursor * 2));
  for (let i = 0; i < clips.length; i++) {
    const clip = clips[i];
    if (!clip.pcm.length || clip.pcm.length % 2) throw new Error('Invalid turn PCM');
    const start = cursor;
    cursor += clip.pcm.length / 2;
    turns.push({
      speaker: clip.speaker,
      text: clip.text,
      source: clip.source,
      sourceStart: clip.sourceStart,
      sourceEnd: clip.sourceEnd,
      startSample: start,
      endSample: cursor,
      pcmSha256: hash(clip.pcm),
    });
    chunks.push(clip.pcm);
    const gap = (gapsMs[i % gapsMs.length] * RATE) / 1000;
    if (!Number.isInteger(gap) || gap < 0) throw new Error('Gap must be whole nonnegative samples');
    chunks.push(Buffer.alloc(gap * 2));
    cursor += gap;
  }
  return { pcm: Buffer.concat(chunks), turns };
}

export function assertDisjoint(enrollment, turns) {
  const enrollmentHashes = new Set(enrollment.map((clip) => clip.pcmSha256));
  for (const turn of turns) {
    if (enrollmentHashes.has(turn.pcmSha256))
      throw new Error('Enrollment audio reused in evaluation');
    for (const enrolled of enrollment) {
      if (
        turn.source === enrolled.source &&
        turn.sourceStart < enrolled.sourceEnd &&
        enrolled.sourceStart < turn.sourceEnd
      ) {
        throw new Error('Enrollment and evaluation source sample ranges overlap');
      }
    }
  }
}

// Fixed-seed noise + narrowband filtering + echo; sample count/timing never changes.
export function adverse(pcm) {
  const out = Buffer.alloc(pcm.length);
  let state = 287;
  let low = 0;
  let prior = 0;
  let high = 0;
  for (let i = 0; i < pcm.length / 2; i++) {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    const sample = pcm.readInt16LE(i * 2);
    high = 0.9 * (high + sample - prior);
    prior = sample;
    low += 0.65 * (high - low);
    const echo = i >= 1280 ? pcm.readInt16LE((i - 1280) * 2) * 0.18 : 0;
    const noise = (state / 4294967296 - 0.5) * 700;
    out.writeInt16LE(
      Math.max(-32768, Math.min(32767, Math.round(low * 0.55 + echo + noise))),
      i * 2
    );
  }
  return out;
}

function synthesize(voice, text, path) {
  execFileSync(
    'say',
    [
      '-v',
      voice,
      '-r',
      '185',
      '-o',
      path,
      '--data-format=LEI16@16000',
      '--channels=1',
      '--file-format=WAVE',
      text,
    ],
    { stdio: 'pipe' }
  );
  return execFileSync(
    'ffmpeg',
    ['-v', 'error', '-i', path, '-f', 's16le', '-ac', '1', '-ar', String(RATE), '-'],
    { maxBuffer: 16 * 1024 * 1024 }
  );
}

export function build(directory, name = 'standard') {
  const selected = fixtureCase(name);
  mkdirSync(dirname(directory), { recursive: true });
  // A fixture generation is immutable; a repeat must use a fresh directory.
  mkdirSync(directory);
  const enrollment = [];
  const profiles = {};
  for (const [speaker, voice] of Object.entries(VOICES)) {
    if (speaker === 'E') continue; // Unenrolled control, deliberately absent from the library.
    const source = `enrollment-${speaker}.wav`;
    const path = join(directory, source);
    const pcm = synthesize(voice, ENROLLMENT, path);
    writeFileSync(path, wav(pcm));
    profiles[speaker] = path;
    enrollment.push({
      speaker,
      source,
      sourceStart: 0,
      sourceEnd: pcm.length / 2,
      pcmSha256: hash(pcm),
    });
  }
  const clips = selected.script.map(([speaker, text], index) => {
    const source = `evaluation-${index}.wav`;
    const trimmed = trimEdges(synthesize(VOICES[speaker], text, join(directory, source)));
    return { ...trimmed, source, speaker, text };
  });
  const { pcm, turns } = assemble(clips);
  if (name === 'short') {
    for (const speaker of Object.keys(VOICES)) {
      if (
        !turns.some(
          (t) =>
            t.speaker === speaker &&
            t.endSample - t.startSample >= RATE * 1.2 &&
            t.endSample - t.startSample <= RATE * 3
        )
      ) {
        throw new Error(`Short fixture needs a natural 1.2–3 second turn for ${speaker}`);
      }
    }
  }
  assertDisjoint(enrollment, turns);
  const noisy = adverse(pcm);
  writeFileSync(join(directory, 'clean.wav'), wav(pcm));
  writeFileSync(join(directory, 'adverse.wav'), wav(noisy));
  const json = (name, value) =>
    writeFileSync(join(directory, name), `${JSON.stringify(value, null, 2)}\n`);
  json('profiles.local.json', profiles);
  json(
    'finals.json',
    turns.map((t) => ({
      start_ms: Math.floor(t.startSample / 16),
      end_ms: Math.ceil(t.endSample / 16),
      text: t.text,
      language: 'en',
    }))
  );
  json(
    'ideal-boundary-finals.json',
    turns.map((t) => ({
      start_ms: Math.floor(t.startSample / 16),
      end_ms: Math.ceil(t.endSample / 16),
      text: t.text,
      language: 'en',
      speaker_label: t.speaker,
    }))
  );
  json(
    'truth.json',
    turns.map((t) => ({ start: t.startSample / RATE, end: t.endSample / RATE, speaker: t.speaker }))
  );
  json(
    'truth-adverse.json',
    turns.map((t) => ({
      start: t.startSample / RATE,
      end: Math.min(pcm.length / 2, t.endSample + 1280) / RATE,
      speaker: t.speaker,
    }))
  );
  const manifest = {
    id: selected.id,
    synthesis: {
      engine: 'macOS say',
      osVersion: execFileSync('sw_vers', ['-productVersion'], { encoding: 'utf8' }).trim(),
      wordsPerMinute: 185,
      format: 'LEI16@16000 mono',
      voiceAssetVersion: 'not exposed by say',
    },
    transformVersion: 'noise-narrowband-echo-v1',
    enrolledSpeakers: ['A', 'B', 'C', 'D'],
    unknownSpeakers: ['E'],
    sampleRate: RATE,
    samples: pcm.length / 2,
    voices: VOICES,
    enrollment,
    turns,
    cleanPcmSha256: hash(pcm),
    adversePcmSha256: hash(noisy),
    limitations: [
      'Synthetic system voices; not natural conversation or demographic coverage.',
      'Truth labels placed utterances, including internal pauses; not frame-level speech activity.',
      'Adverse truth extends each source by the 80ms echo tail and can contain overlap; neither truth file is a frame-level speech activity reference.',
      'Profiles file contains local paths for execution only; never publish it.',
    ],
  };
  json('manifest.json', manifest);
  console.log(
    JSON.stringify({
      fixture: manifest.id,
      durationMs: pcm.length / 32,
      turns: turns.length,
      enrolled: enrollment.length,
      speakers: Object.keys(VOICES).length,
      shortTurns: turns.filter((t) => t.endSample - t.startSample < 19200).length,
      cleanPcmSha256: manifest.cleanPcmSha256,
      adversePcmSha256: manifest.adversePcmSha256,
    })
  );
  return manifest;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  if (process.argv.length < 3 || process.argv.length > 4)
    throw new Error(
      'Usage: node build-synthetic-speaker-fixture.mjs <fresh-output-directory> [standard|short]'
    );
  build(resolve(process.argv[2]), process.argv[3] ?? 'standard');
}
