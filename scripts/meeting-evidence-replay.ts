#!/usr/bin/env -S tsx
import { execFileSync } from 'node:child_process';
/** Local-only preparation/sealing. No network, credentials or private stores. */
import { randomUUID } from 'node:crypto';
import { resolve } from 'node:path';
import {
  type CapturedTranscriptRow,
  type MeetingVendor,
  loadMeetingEvidenceCapture,
} from '../apps/desktop/src/lib/meetingEvidenceCapture.testSupport.js';
import {
  type HeadlessMeetingReplayManifest,
  REPLAY_ARTIFACT_KEYS,
  REPLAY_LIMITATIONS,
  assertReplayDestinationPolicy,
  loadHeadlessMeetingReplay,
  readReplayFile,
  recoverMeetingReplayInput,
  replayHash,
  reserveReplayDestination,
  verifyHeadlessMeetingReplayData,
  writeReplayFile,
} from '../apps/desktop/src/lib/meetingEvidenceReplay.testSupport.js';

function engineSourceDigest(): string {
  // Includes untracked replay helpers as well as tracked Rust/build/config sources.
  // Frontend/API edits by other workers do not change the compiled engine.
  const names = execFileSync('git', [
    'ls-files',
    '-z',
    '--cached',
    '--others',
    '--exclude-standard',
    '--',
    'apps/desktop/src-tauri',
  ])
    .toString()
    .split('\0')
    .filter(Boolean);
  const receipts = [...new Set(names)].sort().map((file) => ({
    file,
    sha256: replayHash(readReplayFile(file, 64 * 1024 * 1024, true)),
  }));
  return replayHash(Buffer.from(JSON.stringify(receipts)));
}
const [mode, vendorValue, sourceDir, outDir] = process.argv.slice(2);
if (
  !['prepare', 'seal'].includes(mode ?? '') ||
  vendorValue !== 'speechmatics' ||
  !sourceDir ||
  !outDir
) {
  throw new Error(
    'usage: meeting-evidence-replay.ts prepare|seal speechmatics SOURCE_DIR NEW_OUT_DIR'
  );
}
const vendor: MeetingVendor = vendorValue;
const encode = (value: unknown): Uint8Array => Buffer.from(JSON.stringify(value));
const write = (name: string, value: unknown): void =>
  writeReplayFile(resolve(outDir, name), encode(value));
if (mode === 'prepare') {
  const source = loadMeetingEvidenceCapture<CapturedTranscriptRow>(sourceDir, vendor);
  if (source.status !== 'verified') throw new Error(`original source refused: ${source.reason}`);
  const sourceManifestBytes = readReplayFile(resolve(sourceDir, `${vendor}-meeting-evidence.json`));
  if (
    JSON.stringify(JSON.parse(Buffer.from(sourceManifestBytes).toString())) !==
    JSON.stringify(source.capture.manifest)
  ) {
    throw new Error('source manifest changed after verification');
  }
  const input = recoverMeetingReplayInput(source.capture, replayHash(sourceManifestBytes));
  const sourceFiles = new Map<string, Uint8Array>([['source_manifest', sourceManifestBytes]]);
  for (const key of ['rows', 'speaker_frames', 'speakers'] as const) {
    const artifact = source.capture.manifest.artifacts[key];
    const bytes = readReplayFile(resolve(sourceDir, artifact.file));
    if (replayHash(bytes) !== artifact.sha256) throw new Error('source changed after verification');
    sourceFiles.set(`source_${key}`, bytes);
  }
  // Freeze the current tracked source identity before any compilation or inference.
  const gitHead = execFileSync('git', ['rev-parse', 'HEAD']).toString().trim();
  const diff = execFileSync('git', ['diff', 'HEAD', '--binary'], {
    maxBuffer: 64 * 1024 * 1024,
  });
  reserveReplayDestination(outDir);
  for (const [key, bytes] of sourceFiles) writeReplayFile(resolve(outDir, `${key}.json`), bytes);
  write('input.json', input);
  write('build.json', {
    git_head: gitHead,
    tracked_diff_sha256: replayHash(diff),
    engine_source_sha256: engineSourceDigest(),
  });
  process.stdout.write(
    `Verified ${input.finals.length} original finals; reserved fresh headless destination.\n`
  );
} else {
  assertReplayDestinationPolicy(outDir);
  const inputBytes = readReplayFile(resolve(outDir, 'input.json'));
  const trace = JSON.parse(
    Buffer.from(readReplayFile(resolve(outDir, 'trace.json'))).toString()
  ) as {
    model_sha256: HeadlessMeetingReplayManifest['execution']['model_sha256'];
    pcm_sha256: string;
  };
  const build = JSON.parse(
    Buffer.from(readReplayFile(resolve(outDir, 'build.json'))).toString()
  ) as {
    git_head: string;
    tracked_diff_sha256: string;
    engine_source_sha256: string;
  };
  if (engineSourceDigest() !== build.engine_source_sha256)
    throw new Error('engine source changed during replay; refusing ambiguous build provenance');
  const generation = randomUUID().replaceAll('-', '');
  const manifest: HeadlessMeetingReplayManifest = {
    schema_version: 3,
    lane: 'headless_replay',
    vendor,
    generation_id: generation,
    artifacts: {} as HeadlessMeetingReplayManifest['artifacts'],
    limitations: REPLAY_LIMITATIONS,
    execution: {
      ...build,
      pcm_sha256: trace.pcm_sha256,
      model_sha256: trace.model_sha256,
      clock: 'production_local_context_clock',
      local_first: true,
    },
  };
  const generatedBytes: Record<string, Uint8Array> = {};
  for (const key of REPLAY_ARTIFACT_KEYS) {
    const bytes = key === 'input' ? inputBytes : readReplayFile(resolve(outDir, `${key}.json`));
    const file = `${vendor}-replay-${generation}-${key}.json`;
    writeReplayFile(resolve(outDir, file), bytes);
    generatedBytes[file] = bytes;
    manifest.artifacts[key] = {
      file,
      sha256: replayHash(bytes),
      bytes: bytes.byteLength,
    };
  }
  const verified = verifyHeadlessMeetingReplayData(vendor, manifest, generatedBytes);
  if (verified.status !== 'verified_headless')
    throw new Error(`headless evidence refused before publication: ${verified.reason}`);
  write('conservation-diagnostics.json', verified.replay.conservation);
  // Publish once only after validating the complete chain, then verify disk readback.
  write(`${vendor}-headless-replay.json`, manifest);
  const result = loadHeadlessMeetingReplay(outDir, vendor);
  if (result.status !== 'verified_headless')
    throw new Error(`headless evidence refused: ${result.reason}`);
  process.stdout.write(
    `Verified headless generation ${generation}; this is not live vendor or native UI evidence.\n`
  );
}
