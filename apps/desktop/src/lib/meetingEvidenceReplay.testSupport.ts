/** Free replay evidence is deliberately a separate type and loader from live capture. */
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  constants,
  closeSync,
  fstatSync,
  lstatSync,
  mkdirSync,
  openSync,
  readFileSync,
  writeFileSync,
} from 'node:fs';
import { basename, dirname, resolve, sep } from 'node:path';
import {
  type CapturedTranscriptRow,
  EVIDENCE_BARRIER_EVENT,
  EVIDENCE_BARRIER_SENTINEL,
  MEETING_FIXTURE_PCM_SHA256,
  type MeetingEvidenceManifest,
  type MeetingVendor,
  type VerifiedMeetingEvidenceCapture,
  verifyMeetingEvidenceCaptureData,
} from './meetingEvidenceCapture.testSupport.js';

export const REPLAY_LIMITATIONS = [
  'no_live_vendor_transport',
  'no_native_ui',
  'no_partial_text',
  'no_lexical_word_timing',
  'original_reconnect_epochs_unavailable',
  'simulated_240ms_audio_delivery',
  'synchronous_acoustic_drain_not_realtime_latency',
  'no_enrolled_library',
] as const;
export interface ReplayFinal {
  sequence: number;
  source_elapsed_ms: number;
  before_frame: number;
  provider_token: string | null;
  row: {
    start_ms: number;
    end_ms: number;
    text: string;
    language: string | null;
    confidence: number | null;
  };
}
export interface ReplayInput {
  vendor: MeetingVendor;
  source_manifest_sha256: string;
  finals: ReplayFinal[];
  frames: {
    source_elapsed_ms: number;
    input_ms: number;
    source_sequence: number;
  }[];
}
export const replayHash = (bytes: Uint8Array): string =>
  createHash('sha256').update(bytes).digest('hex');
const json = (bytes: Uint8Array): unknown =>
  JSON.parse(Buffer.from(bytes).toString('utf8')) as unknown;
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const requireReplay: (condition: unknown, message: string) => asserts condition = (
  condition,
  message
) => {
  if (!condition) throw new Error(message);
};

function required<T>(value: T | undefined): T {
  requireReplay(value !== undefined, 'required replay value absent');
  return value;
}

/** Reconstruct only ledger finals; later split children never become additional input. */
export function recoverMeetingReplayInput(
  source: VerifiedMeetingEvidenceCapture<CapturedTranscriptRow>,
  sourceManifestSha256: string
): ReplayInput {
  const { manifest } = source;
  requireReplay(
    manifest.schema_version === 2 &&
      !manifest.events_truncated &&
      manifest.dropped_events === 0 &&
      manifest.invalid_payloads === 0,
    'complete original schema-v2 ledger required'
  );
  requireReplay(
    manifest.event_delivery_barrier.stream_joined &&
      manifest.event_delivery_barrier.observed_after_join &&
      manifest.event_delivery_barrier.event === EVIDENCE_BARRIER_EVENT &&
      manifest.event_delivery_barrier.sentinel === EVIDENCE_BARRIER_SENTINEL &&
      manifest.events.at(-1)?.kind === 'barrier' &&
      manifest.events.at(-1)?.sequence === manifest.event_delivery_barrier.sequence,
    'original stream barrier required'
  );
  const frameEvents = manifest.events.filter((event) => event.kind === 'frame');
  requireReplay(
    frameEvents.length === 502,
    'registered original 502-frame delivery schedule required'
  );
  const versions = new Map<string, Map<string, ReplayFinal['row']>>();
  for (const frame of source.rows)
    for (const row of frame) {
      const raw = row as CapturedTranscriptRow & { confidence?: number | null };
      const value = {
        start_ms: row.start_ms,
        end_ms: row.end_ms,
        text: row.text,
        language: row.language,
        confidence: raw.confidence ?? null,
      };
      const key = `${row.start_ms}:${row.end_ms}`;
      const values = versions.get(key) ?? new Map<string, ReplayFinal['row']>();
      values.set(JSON.stringify(value), value);
      versions.set(key, values);
    }
  const wordTokens = new Map<string, string>();
  const tokenWords = new Map<string, string>();
  const used = new Set<string>();
  const finals = manifest.events
    .filter((event) => event.kind === 'final')
    .map((event): ReplayFinal => {
      const fail = (detail: string): never => {
        throw new Error(`original final ${event.sequence}: ${detail}`);
      };
      if (
        event.text_truncated ||
        !event.text_tokens?.length ||
        event.start_ms === undefined ||
        event.end_ms === undefined
      )
        fail('missing complete receipt');
      const key = `${event.start_ms}:${event.end_ms}`;
      const candidates = versions.get(key);
      if (!candidates || candidates.size !== 1) fail('missing or ambiguous source/child mapping');
      if (used.has(key)) fail('duplicate final interval cannot be uniquely reconstructed');
      used.add(key);
      const row = required([...required(candidates).values()][0]);
      // Mirrors Rust SessionTokeniser's Unicode alphanumeric/apostrophe normalization.
      const words = row.text
        .split(/\s+/u)
        .filter(Boolean)
        .map((word) =>
          [...word]
            .filter((ch) => /[\p{L}\p{N}']/u.test(ch))
            .join('')
            .toLowerCase()
        )
        .filter(Boolean);
      if (
        words.length !== required(event.text_tokens).length ||
        words.some((word) => [...word].length > 64)
      )
        fail('text receipt length mismatch');
      words.forEach((word, index) => {
        const token = required(required(event.text_tokens)[index]);
        if (
          (wordTokens.has(word) && wordTokens.get(word) !== token) ||
          (tokenWords.has(token) && tokenWords.get(token) !== word)
        )
          fail('text receipt bijection mismatch');
        wordTokens.set(word, token);
        tokenWords.set(token, word);
      });
      const beforeFrame = frameEvents.findIndex((frame) => frame.sequence > event.sequence);
      if (beforeFrame < 0) fail('final has no subsequent original frame');
      return {
        sequence: event.sequence,
        source_elapsed_ms: event.elapsed_ms,
        before_frame: beforeFrame,
        provider_token: event.provider_turn_token ?? null,
        row,
      };
    });
  requireReplay(finals.length > 0, 'original finals absent');
  return {
    vendor: manifest.vendor as MeetingVendor,
    source_manifest_sha256: sourceManifestSha256,
    finals,
    // The original writer feeds 500 240ms chunks, then two closing frames.
    // This is a simulation of that input clock, never a reconstruction of wall-clock audio delivery.
    frames: frameEvents.map((event, index) => ({
      source_elapsed_ms: event.elapsed_ms,
      input_ms: Math.min((index + 1) * 240, 120_000),
      source_sequence: event.sequence,
    })),
  };
}

export interface ReplayArtifact {
  file: string;
  sha256: string;
  bytes: number;
}
export const REPLAY_ARTIFACT_KEYS = [
  'rows',
  'speaker_frames',
  'speakers',
  'input',
  'trace',
  'source_manifest',
  'source_rows',
  'source_speaker_frames',
  'source_speakers',
] as const;
type ReplayArtifactKey = (typeof REPLAY_ARTIFACT_KEYS)[number];
export interface HeadlessMeetingReplayManifest {
  schema_version: 3;
  lane: 'headless_replay';
  vendor: MeetingVendor;
  generation_id: string;
  artifacts: Record<ReplayArtifactKey, ReplayArtifact>;
  limitations: typeof REPLAY_LIMITATIONS;
  execution: {
    git_head: string;
    tracked_diff_sha256: string;
    engine_source_sha256: string;
    pcm_sha256: string;
    model_sha256: { segmentation: string; embedding: string };
    clock: 'production_local_context_clock';
    local_first: true;
  };
}
export interface ReplayConservationDiagnostics {
  status: 'preserved' | 'changed';
  issues: {
    kind: string;
    row_id: string;
    source_sequence?: number;
    frame_index?: number;
    fields?: string[];
  }[];
  truncated: boolean;
}
const INPUT_ROW_FIELDS = ['start_ms', 'end_ms', 'text', 'language', 'confidence'] as const;
function sameInputRow(value: unknown, expected: ReplayFinal['row']): boolean {
  return (
    record(value) &&
    Object.keys(value).sort().join() === [...INPUT_ROW_FIELDS].sort().join() &&
    INPUT_ROW_FIELDS.every((key) => value[key] === expected[key])
  );
}
function returnedRow(value: unknown): value is Record<string, unknown> {
  return (
    record(value) &&
    typeof value.id === 'string' &&
    value.id.length > 0 &&
    typeof value.meeting_id === 'string' &&
    typeof value.text === 'string' &&
    Number.isSafeInteger(value.start_ms) &&
    Number.isSafeInteger(value.end_ms) &&
    Number.isSafeInteger(value.created_at) &&
    (value.language === null || typeof value.language === 'string') &&
    (value.confidence === null ||
      (typeof value.confidence === 'number' && Number.isFinite(value.confidence))) &&
    ['speaker_id', 'turn_key', 'speaker_update_reason'].every(
      (key) => value[key] === null || typeof value[key] === 'string'
    ) &&
    (value.speaker_updated_at === null || Number.isSafeInteger(value.speaker_updated_at))
  );
}
export interface VerifiedHeadlessMeetingReplay {
  manifest: HeadlessMeetingReplayManifest;
  source: VerifiedMeetingEvidenceCapture<CapturedTranscriptRow>;
  input: ReplayInput;
  rows: unknown[][];
  speakerFrames: unknown[][];
  speakers: unknown[];
  trace: Record<string, unknown>;
  conservation: ReplayConservationDiagnostics;
}
export type HeadlessMeetingReplayResult =
  | { status: 'verified_headless'; replay: VerifiedHeadlessMeetingReplay }
  | { status: 'unmeasured'; reason: string };
const LIMIT = 64 * 1024 * 1024;

/** Bounded, no-follow reads are also used by the command-line producer. */
export function readReplayFile(path: string, maximum = LIMIT, allowEmpty = false): Uint8Array {
  const fd = openSync(path, constants.O_RDONLY | constants.O_NOFOLLOW);
  try {
    const stat = fstatSync(fd);
    requireReplay(
      stat.isFile() && (allowEmpty || stat.size > 0) && stat.size <= maximum,
      'unsafe or oversized replay file'
    );
    const bytes = readFileSync(fd);
    requireReplay(bytes.length === stat.size, 'replay file changed while reading');
    return bytes;
  } finally {
    closeSync(fd);
  }
}
/** Raw public-corpus derivatives may only be created in this repository's ignored QA tree. */
export function assertReplayDestinationPolicy(path: string): void {
  const repository = resolve(
    execFileSync('git', ['rev-parse', '--show-toplevel']).toString().trim()
  );
  const qa = resolve(repository, '.qa-fixtures');
  const destination = resolve(path);
  requireReplay(
    destination.startsWith(`${qa}${sep}`),
    'replay destination must be inside ignored .qa-fixtures'
  );
  // Check every existing component, including ancestors above the repository.
  // Canonicalizing first would hide a symlink that crosses the intended boundary.
  for (let current = destination; ; current = dirname(current)) {
    try {
      const stat = lstatSync(current);
      requireReplay(
        !stat.isSymbolicLink() && stat.isDirectory(),
        'replay destination has a symlink or non-directory ancestor'
      );
    } catch (error) {
      if (!record(error) || error.code !== 'ENOENT' || current !== destination) throw error;
    }
    if (dirname(current) === current) break;
  }
  try {
    execFileSync('git', ['check-ignore', '--quiet', '--no-index', '--', destination], {
      cwd: repository,
    });
  } catch {
    throw new Error('replay destination must be git-ignored');
  }
  requireReplay(
    execFileSync('git', ['ls-files', '-z', '--', destination], { cwd: repository }).length === 0,
    'replay destination contains tracked files'
  );
}
export function reserveReplayDestination(path: string): void {
  assertReplayDestinationPolicy(path);
  // No recursive creation: an existing directory, file or symlink is never reused.
  mkdirSync(path, { mode: 0o700 });
}
export function writeReplayFile(path: string, bytes: Uint8Array): void {
  writeFileSync(path, bytes, { flag: 'wx', mode: 0o600 });
}

export function verifyHeadlessMeetingReplayData(
  vendor: MeetingVendor,
  value: unknown,
  bytes: Record<string, Uint8Array>
): HeadlessMeetingReplayResult {
  try {
    requireReplay(
      record(value) &&
        value.schema_version === 3 &&
        value.lane === 'headless_replay' &&
        value.vendor === vendor,
      'explicit headless schema required'
    );
    requireReplay(
      Object.keys(value).sort().join() ===
        [
          'schema_version',
          'lane',
          'vendor',
          'generation_id',
          'artifacts',
          'limitations',
          'execution',
        ]
          .sort()
          .join(),
      'unexpected replay claims'
    );
    requireReplay(
      typeof value.generation_id === 'string' && /^[a-f0-9]{32}$/u.test(value.generation_id),
      'invalid replay generation'
    );
    requireReplay(
      record(value.artifacts) &&
        Object.keys(value.artifacts).sort().join() === [...REPLAY_ARTIFACT_KEYS].sort().join(),
      'original evidence artifacts required'
    );
    const manifest = value as unknown as HeadlessMeetingReplayManifest;
    requireReplay(
      JSON.stringify(manifest.limitations) === JSON.stringify(REPLAY_LIMITATIONS),
      'replay capability limits required'
    );
    for (const key of REPLAY_ARTIFACT_KEYS) {
      const artifact = manifest.artifacts[key];
      requireReplay(
        record(artifact) &&
          Object.keys(artifact).sort().join() === ['file', 'sha256', 'bytes'].sort().join(),
        'invalid replay artifact'
      );
      requireReplay(
        typeof artifact.file === 'string' &&
          artifact.file === `${vendor}-replay-${manifest.generation_id}-${key}.json` &&
          basename(artifact.file) === artifact.file,
        'unsafe replay artifact name'
      );
      requireReplay(
        Number.isSafeInteger(artifact.bytes) &&
          artifact.bytes > 0 &&
          artifact.bytes <= LIMIT &&
          /^[a-f0-9]{64}$/u.test(artifact.sha256),
        'invalid replay artifact bounds'
      );
      requireReplay(
        bytes[artifact.file]?.byteLength === artifact.bytes &&
          replayHash(required(bytes[artifact.file])) === artifact.sha256,
        'replay artifact digest mismatch'
      );
    }
    const read = (key: ReplayArtifactKey): unknown =>
      json(required(bytes[manifest.artifacts[key].file]));
    const sourceManifest = read('source_manifest') as MeetingEvidenceManifest;
    requireReplay(
      record(sourceManifest) && record(sourceManifest.artifacts),
      'original manifest required'
    );
    const sourceBytes: Record<string, Uint8Array> = {};
    for (const key of ['rows', 'speaker_frames', 'speakers'] as const) {
      requireReplay(record(sourceManifest.artifacts[key]), 'original artifact receipt required');
      sourceBytes[sourceManifest.artifacts[key].file] = required(
        bytes[manifest.artifacts[`source_${key}`].file]
      );
    }
    const verified = verifyMeetingEvidenceCaptureData<CapturedTranscriptRow>(
      vendor,
      sourceManifest,
      sourceBytes
    );
    requireReplay(verified.status === 'verified', 'original capture verification failed');
    const source = verified.capture;
    const input = read('input');
    const recovered = recoverMeetingReplayInput(source, manifest.artifacts.source_manifest.sha256);
    requireReplay(
      JSON.stringify(input) === JSON.stringify(recovered),
      'input differs from verified original finals'
    );
    const execution = manifest.execution;
    requireReplay(
      record(execution) &&
        Object.keys(execution).sort().join() ===
          [
            'git_head',
            'tracked_diff_sha256',
            'engine_source_sha256',
            'pcm_sha256',
            'model_sha256',
            'clock',
            'local_first',
          ]
            .sort()
            .join(),
      'execution provenance required'
    );
    requireReplay(
      /^[a-f0-9]{40}$/u.test(execution.git_head) &&
        /^[a-f0-9]{64}$/u.test(execution.tracked_diff_sha256) &&
        /^[a-f0-9]{64}$/u.test(execution.engine_source_sha256) &&
        execution.pcm_sha256 === MEETING_FIXTURE_PCM_SHA256 &&
        execution.clock === 'production_local_context_clock' &&
        execution.local_first === true,
      'invalid execution provenance'
    );
    requireReplay(
      record(execution.model_sha256) &&
        Object.keys(execution.model_sha256).sort().join() ===
          ['embedding', 'segmentation'].join() &&
        Object.values(execution.model_sha256).every(
          (hash) => typeof hash === 'string' && /^[a-f0-9]{64}$/u.test(hash)
        ),
      'model hashes required'
    );
    const rows = read('rows');
    const speakerFrames = read('speaker_frames');
    const speakers = read('speakers');
    const trace = read('trace');
    requireReplay(
      Array.isArray(rows) &&
        rows.length === recovered.frames.length &&
        rows.every(Array.isArray) &&
        Array.isArray(speakerFrames) &&
        speakerFrames.length === rows.length &&
        speakerFrames.every(Array.isArray) &&
        Array.isArray(speakers),
      'invalid replay snapshots'
    );
    requireReplay(
      JSON.stringify(speakers) === JSON.stringify(speakerFrames.at(-1)),
      'terminal roster mismatch'
    );
    requireReplay(
      record(trace) &&
        Array.isArray(trace.frames) &&
        trace.frames.length === rows.length &&
        record(trace.barrier),
      'per-frame trace required'
    );
    requireReplay(
      trace.input_sha256 === manifest.artifacts.input.sha256 &&
        trace.pcm_sha256 === execution.pcm_sha256 &&
        JSON.stringify(trace.model_sha256) === JSON.stringify(execution.model_sha256),
      'engine input receipts mismatch'
    );
    requireReplay(
      Object.keys(trace).sort().join() ===
        ['input_sha256', 'pcm_sha256', 'model_sha256', 'frames', 'final_receipts', 'barrier']
          .sort()
          .join(),
      'unexpected trace claims'
    );
    requireReplay(
      Array.isArray(trace.final_receipts) &&
        trace.final_receipts.length === recovered.finals.length,
      'original final insertion receipts required'
    );
    const conservation: ReplayConservationDiagnostics = {
      status: 'preserved',
      issues: [],
      truncated: false,
    };
    const issueKeys = new Set<string>();
    const issue = (item: ReplayConservationDiagnostics['issues'][number]): void => {
      conservation.status = 'changed';
      const key = `${item.kind}:${item.row_id}:${item.source_sequence ?? ''}:${item.fields?.join(',') ?? ''}`;
      if (issueKeys.has(key)) return;
      issueKeys.add(key);
      if (conservation.issues.length < 8192) conservation.issues.push(item);
      else conservation.truncated = true;
    };
    const insertions = new Map<
      string,
      { row: Record<string, unknown>; source_sequence: number; before_frame: number }
    >();
    for (const [index, receipt] of trace.final_receipts.entries()) {
      const finalEvent = required(recovered.finals[index]);
      requireReplay(
        record(receipt) &&
          receipt.source_sequence === finalEvent.sequence &&
          receipt.source_elapsed_ms === finalEvent.source_elapsed_ms &&
          receipt.insertion_index === index &&
          receipt.before_frame === finalEvent.before_frame &&
          sameInputRow(receipt.source_row, finalEvent.row) &&
          returnedRow(receipt.inserted_row) &&
          receipt.replay_row_id === receipt.inserted_row.id &&
          receipt.provider_token === finalEvent.provider_token &&
          receipt.input_ms === Math.min(finalEvent.before_frame * 240, 120_000),
        'final insertion receipt mismatch'
      );
      const inserted = receipt.inserted_row;
      const id = String(inserted.id);
      const fields = INPUT_ROW_FIELDS.filter((key) => inserted[key] !== finalEvent.row[key]);
      if (fields.length)
        issue({
          kind: 'engine_return_differs_from_input',
          row_id: id,
          source_sequence: finalEvent.sequence,
          fields,
        });
      if (insertions.has(id))
        issue({
          kind: 'engine_returned_duplicate_id',
          row_id: id,
          source_sequence: finalEvent.sequence,
        });
      else
        insertions.set(id, {
          row: receipt.inserted_row,
          source_sequence: finalEvent.sequence,
          before_frame: finalEvent.before_frame,
        });
      if (
        !(rows[finalEvent.before_frame] as unknown[]).some((row) => record(row) && row.id === id)
      ) {
        issue({
          kind: 'returned_row_absent_from_initial_frame',
          row_id: id,
          source_sequence: finalEvent.sequence,
          frame_index: finalEvent.before_frame,
        });
      }
    }
    requireReplay(
      trace.barrier.kind === 'headless-input-and-acoustic-drained-v1' &&
        trace.barrier.acoustic_drained === true &&
        trace.barrier.finals_consumed === recovered.finals.length,
      'headless drain barrier absent'
    );
    let lastWall = 0;
    for (const [index, frame] of trace.frames.entries()) {
      requireReplay(
        record(frame) &&
          frame.input_ms === required(recovered.frames[index]).input_ms &&
          frame.source_elapsed_ms === required(recovered.frames[index]).source_elapsed_ms &&
          typeof frame.wall_elapsed_ms === 'number' &&
          Number.isSafeInteger(frame.wall_elapsed_ms) &&
          frame.wall_elapsed_ms >= lastWall &&
          Array.isArray(frame.receipts),
        'invalid replay frame clocks/receipts'
      );
      lastWall = frame.wall_elapsed_ms;
      const frameRows = rows[index] as unknown[];
      const frameIds = new Set<unknown>();
      for (const row of frameRows.filter(record)) {
        if (frameIds.has(row.id)) {
          issue({ kind: 'output_duplicate_row_id', row_id: String(row.id), frame_index: index });
        }
        frameIds.add(row.id);
      }
      for (const [rowId, insertion] of insertions) {
        if (index >= insertion.before_frame && !frameIds.has(rowId)) {
          issue({
            kind: 'returned_row_absent_from_frame',
            row_id: rowId,
            source_sequence: insertion.source_sequence,
            frame_index: index,
          });
        }
      }
      requireReplay(
        frame.receipts.length === frameRows.length,
        'incomplete replay source decisions'
      );
      for (const [rowIndex, row] of frameRows.entries()) {
        const receipt = frame.receipts[rowIndex];
        requireReplay(
          record(row) &&
            typeof row.id === 'string' &&
            typeof row.text === 'string' &&
            Number.isSafeInteger(row.start_ms) &&
            Number.isSafeInteger(row.end_ms) &&
            record(receipt) &&
            receipt.row_id === row.id &&
            receipt.speaker_id === row.speaker_id &&
            receipt.speaker_update_reason === row.speaker_update_reason &&
            receipt.turn_key === row.turn_key &&
            ['supported', 'ambiguous', 'rejected', 'unavailable'].includes(
              String(receipt.local_candidate_result)
            ),
          'source decision does not match snapshot'
        );
        const rowId = String(row.id);
        const insertion = insertions.get(rowId);
        if (!insertion)
          issue({ kind: 'output_row_without_direct_insertion', row_id: rowId, frame_index: index });
        else {
          const fields = ['text', 'start_ms', 'end_ms'].filter(
            (key) => row[key] !== insertion.row[key]
          );
          if (fields.length)
            issue({
              kind: 'output_differs_from_returned_row',
              row_id: rowId,
              source_sequence: insertion.source_sequence,
              frame_index: index,
              fields,
            });
          if (index < insertion.before_frame)
            issue({
              kind: 'row_observed_before_insertion',
              row_id: rowId,
              source_sequence: insertion.source_sequence,
              frame_index: index,
            });
        }
        if (Number(row.start_ms) < 0 || Number(row.end_ms) < Number(row.start_ms))
          issue({ kind: 'invalid_output_range', row_id: rowId, frame_index: index });
      }
    }
    return {
      status: 'verified_headless',
      replay: {
        manifest,
        source,
        input: recovered,
        rows,
        speakerFrames,
        speakers,
        trace,
        conservation,
      },
    };
  } catch (error) {
    return {
      status: 'unmeasured',
      reason: error instanceof Error ? error.message : 'malformed replay evidence',
    };
  }
}

export function loadHeadlessMeetingReplay(
  dir: string,
  vendor: MeetingVendor
): HeadlessMeetingReplayResult {
  try {
    const manifest = json(
      readReplayFile(resolve(dir, `${vendor}-headless-replay.json`), 32 * 1024 * 1024)
    );
    requireReplay(record(manifest) && record(manifest.artifacts), 'headless manifest absent');
    const bytes: Record<string, Uint8Array> = {};
    for (const key of REPLAY_ARTIFACT_KEYS) {
      const artifact = manifest.artifacts[key];
      requireReplay(
        record(artifact) &&
          typeof artifact.file === 'string' &&
          basename(artifact.file) === artifact.file,
        'unsafe replay path'
      );
      bytes[artifact.file] = readReplayFile(resolve(dir, artifact.file));
    }
    return verifyHeadlessMeetingReplayData(vendor, manifest, bytes);
  } catch (error) {
    return {
      status: 'unmeasured',
      reason: error instanceof Error ? error.message : 'replay load failed',
    };
  }
}
