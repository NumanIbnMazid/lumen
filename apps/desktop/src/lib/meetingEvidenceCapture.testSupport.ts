import { createHash } from 'node:crypto';
import { constants, closeSync, fstatSync, lstatSync, openSync, readSync } from 'node:fs';
import { basename, dirname, resolve } from 'node:path';
import type { TranscriptPresentation, TranscriptSegment } from '../hooks/useTranscript.js';
import { normalizePresentation } from './transcriptPresentation.js';
import { backendTurnKey } from './transcriptTurns.js';

export const MEETING_FIXTURE_ID = 'ami-es2004a-720-840';
export const MEETING_FIXTURE_PCM_SHA256 =
  'e7bdcba69cb93fda0af8cbe38bdcb5738472efc3dd244837b5cf5e9affd881a3';
export const EVIDENCE_BARRIER_EVENT = 'transcript-evidence-barrier';
export const EVIDENCE_BARRIER_SENTINEL = 'ordered-transcript-events-drained-v1';
export const MAX_PARTIAL_FINAL_HANDOFF_MS = 15_000;
export const MAX_MEETING_EVIDENCE_MANIFEST_BYTES = 32 * 1024 * 1024;
export const MAX_MEETING_ROWS_BYTES = 64 * 1024 * 1024;
export const MAX_MEETING_SPEAKER_FRAMES_BYTES = 16 * 1024 * 1024;
export const MAX_MEETING_SPEAKERS_BYTES = 1024 * 1024;
export const MAX_MEETING_FINAL_LABELS_BYTES = 8 * 1024 * 1024;

const MAX_LEDGER_EVENTS = 20_000;
// No capture can produce more "final" ledger events than MAX_LEDGER_EVENTS
// allows in the first place (`MeetingEvidenceState::push` drops anything past
// it), so the sidecar's own entry array shares that bound.
const MAX_FINAL_LABEL_ENTRIES = MAX_LEDGER_EVENTS;
const MAX_FRAME_COUNT = 2_000;
const MAX_ROW_MEMBERSHIPS = 8_192;
const MAX_EVENT_TEXT_TOKENS = 96;
const MAX_IDENTIFIER_BYTES = 256;
const MAX_COUNTER = 2_000_000;
const MAX_REASON_BYTES = 1_024;
const ARTIFACT_KEYS = ['rows', 'speaker_frames', 'speakers'] as const;
const EVENT_KINDS = new Set(['partial', 'final', 'frame', 'barrier']);
const BOUNDARY_PIPELINE_KEYS = [
  'candidate_recorded',
  'candidate_confirmed',
  'candidate_expired',
  'admission_rejected_rate',
  'admitted',
  'admitted_deferred',
  'deferred_expired',
  'queue_offered',
  'queue_accepted',
  'queue_dropped',
  'jobs_consumed_current',
  'jobs_consumed_stale',
  'inference_entered',
  'inference_with_embeddings',
  'inference_empty',
  'inference_error',
  'plans_offered',
  'plans_accepted',
  'plans_rejected',
  'plans_completed',
  'plans_failed',
  'commits_attempted',
  'commits_succeeded',
  'commit_stale_retries',
  'commits_rejected',
  'committed_row_swaps',
] as const;

export const MEETING_VENDORS = ['speechmatics', 'soniox', 'elevenlabs'] as const;
export type MeetingVendor = (typeof MEETING_VENDORS)[number];

export interface EvidenceCapability {
  measurable: boolean;
  reason: string;
}

export interface MeetingEvidenceEvent {
  sequence: number;
  elapsed_ms: number;
  kind: string;
  frame_index?: number;
  start_ms?: number;
  end_ms?: number;
  text_tokens?: string[];
  text_truncated?: boolean;
  row_token?: string;
  speaker_token?: string;
  turn_key?: string;
  owner_token?: string;
  owner_provenance?: string;
  provider_turn_token?: string;
  local_candidate_token?: string;
  local_candidate_result?: string;
  assignment_reason?: string;
}

export type SonioxBoundaryPipelineSnapshot = Record<
  (typeof BOUNDARY_PIPELINE_KEYS)[number],
  number
>;

export interface ArtifactEvidence {
  file: string;
  sha256: string;
  bytes: number;
  frame_count: number;
}

export interface RowMembershipEvidence {
  row_token: string;
  turn_key: string;
}

/**
 * One vendor final's diarization-label evidence, as written by
 * `write_final_labels_sidecar` (`live_vendor_session.rs`) beside the row and
 * speaker-frame artifacts of the same generation. `provider_token` is the
 * same scoped, opaque `provider_turn_token` the event ledger already carries
 * — equal tokens mean the vendor asserted the same speaker, never a name or
 * raw vendor id (LUM-0055) — and is `null`, never `""`, when the final
 * carried no vendor label, when the raw label was rejected for length, or
 * when the session-local token space was exhausted; the three are not
 * distinguishable from this file alone. Unequal tokens do **not** mean
 * different speakers: tokens are scoped per vendor epoch, so a reconnect can
 * hand the same speaker a different token in the new epoch.
 *
 * `(start_ms, end_ms)` is the only key a reader has, and it inherits the
 * writer's `json_i64` clamp (`[-60_000, 600_000]` ms) — past ten minutes of
 * capture, later finals can share a clamped `end_ms` and stop being unique.
 */
export interface FinalLabelEntry {
  start_ms: number;
  end_ms: number;
  provider_token: string | null;
}

/**
 * `absent` means the file genuinely does not exist for this generation —
 * exactly what every capture written before this sidecar existed looks like.
 * `malformed` means the opposite: something is there and unusable (unsafe
 * capture directory, unreadable or oversized file, invalid JSON, a shape
 * failure, or a label count that disagrees with `manifest.counts.finals`) —
 * collapsing that into `absent` would silently turn "this evidence is
 * corrupt" into "this capture is just old", which is the failure mode this
 * project keeps paying for.
 */
export type FinalLabelsResult =
  | { status: 'present'; labels: FinalLabelEntry[] }
  | { status: 'malformed'; reason: string }
  | { status: 'absent' };

/** The persisted row fields shared by every public meeting-capture reader. */
export interface CapturedTranscriptRow {
  presentation?: TranscriptPresentation | null;
  id: string;
  meeting_id: string;
  start_ms: number;
  end_ms: number;
  text: string;
  language: string | null;
  speaker_id: string | null;
  speaker_updated_at: number | null;
  speaker_update_reason: string | null;
  turn_key?: string | null;
  turnKey?: string | null;
}

/**
 * Project one captured row through the same backend-membership validator as the
 * live surface. Legacy rows stay keyless; malformed or conflicting aliases can
 * never select row membership.
 */
export function capturedRowToTranscriptSegment(row: CapturedTranscriptRow): TranscriptSegment {
  return {
    id: row.id,
    meeting_id: row.meeting_id,
    start_ms: row.start_ms,
    end_ms: row.end_ms,
    text: row.text,
    language: row.language,
    speaker_id: row.speaker_id,
    speaker_updated_at: row.speaker_updated_at,
    speaker_update_reason: row.speaker_update_reason,
    turn_key: backendTurnKey(row),
    ...(row.presentation !== undefined
      ? { presentation: normalizePresentation(row.presentation, row.text) }
      : {}),
  };
}

export interface MeetingEvidenceManifest {
  schema_version: number;
  vendor: string;
  generation_id: string;
  fixture: {
    id: string;
    pcm_sha256: string;
    sample_format: string;
    sample_rate_hz: number;
    channels: number;
    samples: number;
    duration_ms: number;
  };
  events_truncated: boolean;
  dropped_events: number;
  invalid_payloads: number;
  event_delivery_barrier: {
    event: string;
    sentinel: string;
    stream_joined: boolean;
    observed_after_join: boolean;
    sequence?: number;
  };
  artifacts: {
    rows: ArtifactEvidence;
    speaker_frames: ArtifactEvidence;
    speakers: ArtifactEvidence;
  };
  counts: {
    events: number;
    partials: number;
    finals: number;
    frames: number;
    late_attributions: number;
  };
  capabilities: {
    partial_to_final_handoff: EvidenceCapability;
    late_attribution: EvidenceCapability;
    displayed_unknown_dwell: EvidenceCapability;
    asr_recalled_short_interjection_ownership: EvidenceCapability;
    provider_boundary_evidence: EvidenceCapability;
    local_acoustic_evidence: EvidenceCapability;
    stable_turn_membership: EvidenceCapability;
    boundary_pipeline_observability?: EvidenceCapability;
  };
  boundary_pipeline?: SonioxBoundaryPipelineSnapshot | null;
  row_memberships: RowMembershipEvidence[];
  events: MeetingEvidenceEvent[];
}

export interface VerifiedMeetingEvidenceCapture<TRow = unknown, TSpeaker = unknown> {
  manifest: MeetingEvidenceManifest;
  rows: TRow[][];
  speakerFrames: TSpeaker[][];
  speakers: TSpeaker[];
}

export type MeetingEvidenceCaptureResult<TRow = unknown, TSpeaker = unknown> =
  | { status: 'verified'; capture: VerifiedMeetingEvidenceCapture<TRow, TSpeaker> }
  | { status: 'unmeasured'; reason: string };

export type EvidenceLane =
  | 'partial_to_final_handoff'
  | 'late_attribution'
  | 'displayed_unknown_dwell'
  | 'stable_turn_membership'
  | 'boundary_pipeline_observability';

type ArtifactKey = (typeof ARTIFACT_KEYS)[number];
type ArtifactBytes = Record<string, Uint8Array>;
type EnvelopeResult =
  | { status: 'valid'; manifest: MeetingEvidenceManifest }
  | { status: 'invalid'; reason: string };

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

function isSafeInteger(value: unknown, maximum: number): value is number {
  return Number.isSafeInteger(value) && (value as number) >= 0 && (value as number) <= maximum;
}

function isBoundedString(value: unknown, maximum = MAX_IDENTIFIER_BYTES): value is string {
  return typeof value === 'string' && value.length > 0 && Buffer.byteLength(value) <= maximum;
}

function hasExactlyKeys(value: Record<string, unknown>, expected: readonly string[]): boolean {
  const actual = Object.keys(value).sort();
  const wanted = [...expected].sort();
  return actual.length === wanted.length && actual.every((key, index) => key === wanted[index]);
}

function hasOnlyKeys(
  value: Record<string, unknown>,
  allowed: readonly string[],
  required: readonly string[]
): boolean {
  const keys = Object.keys(value);
  const allowedSet = new Set(allowed);
  return keys.every((key) => allowedSet.has(key)) && required.every((key) => key in value);
}

function validBoundaryPipeline(value: unknown): value is SonioxBoundaryPipelineSnapshot {
  if (!isRecord(value) || !hasExactlyKeys(value, BOUNDARY_PIPELINE_KEYS)) return false;
  if (!BOUNDARY_PIPELINE_KEYS.every((key) => isSafeInteger(value[key], MAX_COUNTER))) return false;
  const counts = value as SonioxBoundaryPipelineSnapshot;
  return (
    counts.candidate_confirmed + counts.candidate_expired <= counts.candidate_recorded &&
    counts.admitted_deferred <= counts.admitted &&
    counts.deferred_expired <= counts.admitted_deferred &&
    counts.queue_offered <= counts.admitted &&
    counts.queue_offered === counts.queue_accepted + counts.queue_dropped &&
    counts.jobs_consumed_current + counts.jobs_consumed_stale <= counts.queue_accepted &&
    counts.inference_entered <= counts.jobs_consumed_current &&
    counts.inference_with_embeddings + counts.inference_empty + counts.inference_error <=
      counts.inference_entered &&
    counts.plans_offered <= counts.inference_with_embeddings + counts.commit_stale_retries &&
    counts.plans_offered === counts.plans_accepted + counts.plans_rejected &&
    counts.plans_completed + counts.plans_failed <= counts.plans_accepted &&
    counts.commits_attempted <= counts.plans_completed &&
    counts.commits_attempted ===
      counts.commits_succeeded + counts.commit_stale_retries + counts.commits_rejected &&
    counts.committed_row_swaps <= 64 * counts.commits_succeeded
  );
}

function boundaryPipelineTerminal(counts: SonioxBoundaryPipelineSnapshot): boolean {
  return (
    counts.candidate_confirmed + counts.candidate_expired === counts.candidate_recorded &&
    counts.queue_offered + counts.deferred_expired === counts.admitted &&
    counts.jobs_consumed_current + counts.jobs_consumed_stale === counts.queue_accepted &&
    counts.inference_entered === counts.jobs_consumed_current &&
    counts.inference_with_embeddings + counts.inference_empty + counts.inference_error ===
      counts.inference_entered &&
    counts.plans_completed + counts.plans_failed === counts.plans_accepted &&
    counts.commits_attempted === counts.plans_completed
  );
}

export function sha256Hex(bytes: Uint8Array): string {
  return createHash('sha256').update(bytes).digest('hex');
}

export function artifactEvidence(
  file: string,
  bytes: Uint8Array,
  frameCount: number
): ArtifactEvidence {
  return { file, sha256: sha256Hex(bytes), bytes: bytes.byteLength, frame_count: frameCount };
}

function generationFile(vendor: MeetingVendor, generation: string, suffix: string): string {
  return `${vendor}-meeting-${generation}-${suffix}.json`;
}

function validArtifact(
  artifact: unknown,
  expectedFile: string,
  maximumBytes: number,
  maximumFrames: number,
  exact: boolean
): artifact is ArtifactEvidence {
  if (!isRecord(artifact)) return false;
  return (
    (!exact || hasExactlyKeys(artifact, ['file', 'sha256', 'bytes', 'frame_count'])) &&
    artifact.file === expectedFile &&
    basename(expectedFile) === expectedFile &&
    typeof artifact.sha256 === 'string' &&
    /^[0-9a-f]{64}$/.test(artifact.sha256) &&
    isSafeInteger(artifact.bytes, maximumBytes) &&
    artifact.bytes >= 2 &&
    isSafeInteger(artifact.frame_count, maximumFrames)
  );
}

function validCapability(value: unknown): value is EvidenceCapability {
  return (
    isRecord(value) &&
    hasExactlyKeys(value, ['measurable', 'reason']) &&
    typeof value.measurable === 'boolean' &&
    typeof value.reason === 'string' &&
    Buffer.byteLength(value.reason) <= MAX_REASON_BYTES
  );
}

function validEvent(value: unknown, exact: boolean): value is MeetingEvidenceEvent {
  if (!isRecord(value)) return false;
  if (
    exact &&
    !hasOnlyKeys(
      value,
      [
        'sequence',
        'elapsed_ms',
        'kind',
        'frame_index',
        'start_ms',
        'end_ms',
        'text_tokens',
        'text_truncated',
        'row_token',
        'speaker_token',
        'turn_key',
        'owner_token',
        'owner_provenance',
        'provider_turn_token',
        'local_candidate_token',
        'local_candidate_result',
        'assignment_reason',
      ],
      ['sequence', 'elapsed_ms', 'kind']
    )
  ) {
    return false;
  }
  if (
    !isSafeInteger(value.sequence, MAX_LEDGER_EVENTS) ||
    !isSafeInteger(value.elapsed_ms, MAX_COUNTER) ||
    typeof value.kind !== 'string' ||
    !EVENT_KINDS.has(value.kind)
  ) {
    return false;
  }
  if (value.frame_index !== undefined && !isSafeInteger(value.frame_index, MAX_FRAME_COUNT)) {
    return false;
  }
  if (value.kind === 'frame' && value.frame_index === undefined) return false;
  for (const field of ['start_ms', 'end_ms'] as const) {
    if (value[field] !== undefined && !isSafeInteger(value[field], MAX_COUNTER)) return false;
  }
  if (value.text_truncated !== undefined && typeof value.text_truncated !== 'boolean') return false;
  if (value.text_tokens !== undefined) {
    if (
      !Array.isArray(value.text_tokens) ||
      value.text_tokens.length > MAX_EVENT_TEXT_TOKENS ||
      !value.text_tokens.every((token) => typeof token === 'string' && /^w\d{4,8}$/.test(token))
    ) {
      return false;
    }
  }
  for (const [field, pattern] of [
    ['row_token', /^r\d{4,8}$/],
    ['speaker_token', /^s\d{4,8}$/],
    ['turn_key', /^t\d{4,8}$/],
    ['owner_token', /^o\d{4,8}$/],
    ['provider_turn_token', /^p\d{4,8}$/],
    ['local_candidate_token', /^c\d{4,8}$/],
  ] as const) {
    const token = value[field];
    if (token !== undefined && (typeof token !== 'string' || !pattern.test(token))) return false;
  }
  for (const field of [
    'owner_provenance',
    'local_candidate_result',
    'assignment_reason',
  ] as const) {
    if (value[field] !== undefined && !isBoundedString(value[field])) return false;
  }
  return true;
}

function validRowMembership(value: unknown): value is RowMembershipEvidence {
  return (
    isRecord(value) &&
    hasExactlyKeys(value, ['row_token', 'turn_key']) &&
    typeof value.row_token === 'string' &&
    /^r\d{4,8}$/.test(value.row_token) &&
    typeof value.turn_key === 'string' &&
    /^t\d{4,8}$/.test(value.turn_key)
  );
}

function validFinalLabelEntry(value: unknown): value is FinalLabelEntry {
  return (
    isRecord(value) &&
    hasExactlyKeys(value, ['start_ms', 'end_ms', 'provider_token']) &&
    isSafeInteger(value.start_ms, MAX_COUNTER) &&
    isSafeInteger(value.end_ms, MAX_COUNTER) &&
    (value.provider_token === null ||
      (typeof value.provider_token === 'string' && /^p\d{4,8}$/.test(value.provider_token)))
  );
}

function envelope(vendor: MeetingVendor, value: unknown): EnvelopeResult {
  if (!isRecord(value)) return { status: 'invalid', reason: 'manifest shape is invalid' };
  if (value.schema_version !== 1 && value.schema_version !== 2) {
    return { status: 'invalid', reason: 'supported evidence schema absent' };
  }
  const schemaV2 = value.schema_version === 2;
  if (
    schemaV2 &&
    !hasExactlyKeys(value, [
      'schema_version',
      'vendor',
      'generation_id',
      'fixture',
      'events_truncated',
      'dropped_events',
      'invalid_payloads',
      'event_delivery_barrier',
      'artifacts',
      'counts',
      'capabilities',
      'boundary_pipeline',
      'row_memberships',
      'events',
    ])
  ) {
    return { status: 'invalid', reason: 'schema-v2 manifest key set is invalid' };
  }
  if (!schemaV2 && value.boundary_pipeline !== undefined) {
    return { status: 'invalid', reason: 'schema-v1 boundary counters are invalid' };
  }
  if (value.vendor !== vendor) return { status: 'invalid', reason: 'manifest vendor mismatch' };
  if (typeof value.generation_id !== 'string' || !/^[0-9a-f]{32}$/.test(value.generation_id)) {
    return { status: 'invalid', reason: 'unsafe generation id' };
  }

  const fixture = value.fixture;
  if (
    !isRecord(fixture) ||
    (schemaV2 &&
      !hasExactlyKeys(fixture, [
        'id',
        'pcm_sha256',
        'sample_format',
        'sample_rate_hz',
        'channels',
        'samples',
        'duration_ms',
      ])) ||
    fixture.id !== MEETING_FIXTURE_ID ||
    fixture.pcm_sha256 !== MEETING_FIXTURE_PCM_SHA256 ||
    fixture.sample_format !== 'pcm_s16le' ||
    fixture.sample_rate_hz !== 16_000 ||
    fixture.channels !== 1 ||
    fixture.samples !== 1_920_000 ||
    fixture.duration_ms !== 120_000
  ) {
    return {
      status: 'invalid',
      reason: 'manifest does not attest the registered public AMI PCM fixture',
    };
  }

  if (
    typeof value.events_truncated !== 'boolean' ||
    !isSafeInteger(value.dropped_events, MAX_LEDGER_EVENTS) ||
    !isSafeInteger(value.invalid_payloads, MAX_LEDGER_EVENTS)
  ) {
    return { status: 'invalid', reason: 'manifest evidence counters are invalid' };
  }

  const counts = value.counts;
  if (
    !isRecord(counts) ||
    (schemaV2 &&
      !hasExactlyKeys(counts, ['events', 'partials', 'finals', 'frames', 'late_attributions'])) ||
    !isSafeInteger(counts.events, MAX_LEDGER_EVENTS) ||
    !isSafeInteger(counts.partials, MAX_LEDGER_EVENTS) ||
    !isSafeInteger(counts.finals, MAX_LEDGER_EVENTS) ||
    !isSafeInteger(counts.frames, MAX_FRAME_COUNT) ||
    !isSafeInteger(counts.late_attributions, MAX_COUNTER)
  ) {
    return { status: 'invalid', reason: 'manifest evidence counters are invalid' };
  }

  const barrier = value.event_delivery_barrier;
  if (
    !isRecord(barrier) ||
    (schemaV2 &&
      !hasOnlyKeys(
        barrier,
        ['event', 'sentinel', 'stream_joined', 'observed_after_join', 'sequence'],
        ['event', 'sentinel', 'stream_joined', 'observed_after_join']
      )) ||
    typeof barrier.event !== 'string' ||
    typeof barrier.sentinel !== 'string' ||
    typeof barrier.stream_joined !== 'boolean' ||
    typeof barrier.observed_after_join !== 'boolean' ||
    (barrier.sequence !== undefined && !isSafeInteger(barrier.sequence, MAX_LEDGER_EVENTS))
  ) {
    return { status: 'invalid', reason: 'event barrier metadata is invalid' };
  }

  const artifacts = value.artifacts;
  if (!isRecord(artifacts) || !hasExactlyKeys(artifacts, ARTIFACT_KEYS)) {
    return { status: 'invalid', reason: 'manifest artifact set is invalid' };
  }
  const expected = {
    rows: generationFile(vendor, value.generation_id, 'rows'),
    speaker_frames: generationFile(vendor, value.generation_id, 'speaker-frames'),
    speakers: generationFile(vendor, value.generation_id, 'speakers'),
  };
  const maximumBytes: Record<ArtifactKey, number> = {
    rows: MAX_MEETING_ROWS_BYTES,
    speaker_frames: MAX_MEETING_SPEAKER_FRAMES_BYTES,
    speakers: MAX_MEETING_SPEAKERS_BYTES,
  };
  const maximumFrames: Record<ArtifactKey, number> = {
    rows: MAX_FRAME_COUNT,
    speaker_frames: MAX_FRAME_COUNT,
    speakers: 1,
  };
  for (const key of ARTIFACT_KEYS) {
    if (
      !validArtifact(artifacts[key], expected[key], maximumBytes[key], maximumFrames[key], schemaV2)
    ) {
      return { status: 'invalid', reason: `${key} artifact metadata is invalid` };
    }
  }

  const capabilities = value.capabilities;
  const capabilityKeys = [
    'partial_to_final_handoff',
    'late_attribution',
    'displayed_unknown_dwell',
    'asr_recalled_short_interjection_ownership',
    'provider_boundary_evidence',
    'local_acoustic_evidence',
    'stable_turn_membership',
  ] as const;
  const schemaV2CapabilityKeys = [...capabilityKeys, 'boundary_pipeline_observability'] as const;
  if (
    !isRecord(capabilities) ||
    (schemaV2 && !hasExactlyKeys(capabilities, schemaV2CapabilityKeys)) ||
    (!schemaV2 && capabilities.boundary_pipeline_observability !== undefined) ||
    !(schemaV2 ? schemaV2CapabilityKeys : capabilityKeys).every((key) =>
      validCapability(capabilities[key])
    )
  ) {
    return { status: 'invalid', reason: 'manifest capability metadata is invalid' };
  }

  if (schemaV2) {
    const boundary = value.boundary_pipeline;
    const capability = capabilities.boundary_pipeline_observability as EvidenceCapability;
    if (vendor !== 'soniox') {
      if (boundary !== null || capability.measurable) {
        return { status: 'invalid', reason: 'non-Soniox boundary counters are invalid' };
      }
    } else if (boundary !== null && !validBoundaryPipeline(boundary)) {
      return { status: 'invalid', reason: 'Soniox boundary counters are invalid' };
    } else if (
      capability.measurable &&
      (boundary === null || !boundaryPipelineTerminal(boundary as SonioxBoundaryPipelineSnapshot))
    ) {
      return { status: 'invalid', reason: 'measured boundary counters are not terminal' };
    }
  }

  if (
    !Array.isArray(value.row_memberships) ||
    value.row_memberships.length > MAX_ROW_MEMBERSHIPS ||
    !value.row_memberships.every(validRowMembership)
  ) {
    return { status: 'invalid', reason: 'row membership evidence is invalid' };
  }
  if (
    !Array.isArray(value.events) ||
    value.events.length > MAX_LEDGER_EVENTS ||
    !value.events.every((event) => validEvent(event, schemaV2))
  ) {
    return { status: 'invalid', reason: 'event ledger shape is invalid' };
  }
  return { status: 'valid', manifest: value as unknown as MeetingEvidenceManifest };
}

function parseArray(bytes: Uint8Array): unknown[] | null {
  try {
    const parsed = JSON.parse(Buffer.from(bytes).toString('utf8')) as unknown;
    return Array.isArray(parsed) ? parsed : null;
  } catch {
    return null;
  }
}

function validRow(value: unknown): value is Record<string, unknown> {
  if (!isRecord(value) || !isBoundedString(value.id)) return false;
  if (value.speaker_id !== null && !isBoundedString(value.speaker_id)) return false;
  if (value.owner_id !== undefined && value.owner_id !== null && !isBoundedString(value.owner_id)) {
    return false;
  }
  if (value.turn_key !== undefined && !isBoundedString(value.turn_key)) return false;
  return true;
}

function validSpeaker(value: unknown): value is Record<string, unknown> {
  return isRecord(value) && isBoundedString(value.id);
}

function artifactBytesShape(
  manifest: MeetingEvidenceManifest,
  value: unknown
): value is ArtifactBytes {
  if (!isRecord(value)) return false;
  const expected = ARTIFACT_KEYS.map((key) => manifest.artifacts[key].file);
  return (
    hasExactlyKeys(value, expected) && expected.every((file) => value[file] instanceof Uint8Array)
  );
}

export function verifyMeetingEvidenceCaptureData<TRow = unknown, TSpeaker = unknown>(
  vendor: MeetingVendor,
  manifestValue: unknown,
  artifactBytesValue: unknown
): MeetingEvidenceCaptureResult<TRow, TSpeaker> {
  try {
    const checked = envelope(vendor, manifestValue);
    if (checked.status === 'invalid') return { status: 'unmeasured', reason: checked.reason };
    const { manifest } = checked;
    if (!artifactBytesShape(manifest, artifactBytesValue)) {
      return { status: 'unmeasured', reason: 'capture artifact byte set is invalid' };
    }
    const artifactBytes = artifactBytesValue;
    for (const key of ARTIFACT_KEYS) {
      const artifact = manifest.artifacts[key];
      const bytes = artifactBytes[artifact.file] as Uint8Array;
      if (bytes.byteLength !== artifact.bytes || sha256Hex(bytes) !== artifact.sha256) {
        return { status: 'unmeasured', reason: 'artifact size/digest mismatch' };
      }
    }

    const rowsValue = parseArray(artifactBytes[manifest.artifacts.rows.file] as Uint8Array);
    const speakerFramesValue = parseArray(
      artifactBytes[manifest.artifacts.speaker_frames.file] as Uint8Array
    );
    const speakersValue = parseArray(artifactBytes[manifest.artifacts.speakers.file] as Uint8Array);
    if (!rowsValue || !speakerFramesValue || !speakersValue) {
      return { status: 'unmeasured', reason: 'capture artifact JSON is invalid' };
    }
    if (
      !rowsValue.every((frame) => Array.isArray(frame) && frame.every((row) => validRow(row))) ||
      !speakerFramesValue.every(
        (frame) => Array.isArray(frame) && frame.every((speaker) => validSpeaker(speaker))
      ) ||
      !speakersValue.every(validSpeaker) ||
      rowsValue.length !== manifest.artifacts.rows.frame_count ||
      speakerFramesValue.length !== manifest.artifacts.speaker_frames.frame_count ||
      manifest.artifacts.speakers.frame_count !== 1 ||
      rowsValue.length !== speakerFramesValue.length
    ) {
      return { status: 'unmeasured', reason: 'artifact rows or frame counts are invalid' };
    }

    if (manifest.counts.events !== manifest.events.length) {
      return { status: 'unmeasured', reason: 'event count does not match the ledger' };
    }
    const ordered = manifest.events.every(
      (event, index) =>
        event.sequence === index &&
        (index === 0 || event.elapsed_ms >= (manifest.events[index - 1]?.elapsed_ms ?? 0))
    );
    const frameEvents = manifest.events.filter((event) => event.kind === 'frame');
    const partialEvents = manifest.events.filter((event) => event.kind === 'partial');
    const finalEvents = manifest.events.filter((event) => event.kind === 'final');
    const contiguousFrames = frameEvents.every((event, index) => event.frame_index === index);
    if (
      !ordered ||
      !contiguousFrames ||
      partialEvents.length !== manifest.counts.partials ||
      finalEvents.length !== manifest.counts.finals ||
      frameEvents.length !== manifest.counts.frames ||
      frameEvents.length !== rowsValue.length
    ) {
      return { status: 'unmeasured', reason: 'ordered frame references are invalid' };
    }
    return {
      status: 'verified',
      capture: {
        manifest,
        rows: rowsValue as TRow[][],
        speakerFrames: speakerFramesValue as TSpeaker[][],
        speakers: speakersValue as TSpeaker[],
      },
    };
  } catch {
    return { status: 'unmeasured', reason: 'capture evidence is malformed' };
  }
}

type BoundedReadResult =
  | { status: 'read'; bytes: Uint8Array }
  | { status: 'absent' }
  | { status: 'unsafe' };

function readRegularNoFollow(
  path: string,
  maximumBytes: number,
  expectedBytes?: number
): BoundedReadResult {
  let before: ReturnType<typeof lstatSync>;
  try {
    before = lstatSync(path);
  } catch {
    return { status: 'absent' };
  }
  if (
    before.isSymbolicLink() ||
    !before.isFile() ||
    before.size > maximumBytes ||
    (expectedBytes !== undefined && before.size !== expectedBytes)
  ) {
    return { status: 'unsafe' };
  }

  let descriptor: number | null = null;
  try {
    descriptor = openSync(path, constants.O_RDONLY | constants.O_NOFOLLOW);
    const opened = fstatSync(descriptor);
    if (
      !opened.isFile() ||
      opened.size !== before.size ||
      opened.size > maximumBytes ||
      (expectedBytes !== undefined && opened.size !== expectedBytes)
    ) {
      return { status: 'unsafe' };
    }
    const bytes = Buffer.alloc(opened.size);
    let offset = 0;
    while (offset < bytes.byteLength) {
      const read = readSync(descriptor, bytes, offset, bytes.byteLength - offset, offset);
      if (read === 0) return { status: 'unsafe' };
      offset += read;
    }
    return { status: 'read', bytes };
  } catch {
    return { status: 'unsafe' };
  } finally {
    if (descriptor !== null) {
      try {
        closeSync(descriptor);
      } catch {
        // The read already failed closed; do not surface path-bearing OS details.
      }
    }
  }
}

function safeCaptureDirectory(captureDir: string): boolean {
  const resolved = resolve(captureDir);
  const qaDir = dirname(resolved);
  if (basename(resolved) !== 'live-sequence' || basename(qaDir) !== '.qa-fixtures') return false;
  try {
    const qa = lstatSync(qaDir);
    if (qa.isSymbolicLink() || !qa.isDirectory()) return false;
    const live = lstatSync(resolved);
    return !live.isSymbolicLink() && live.isDirectory();
  } catch {
    return false;
  }
}

export function loadMeetingEvidenceCapture<TRow = unknown, TSpeaker = unknown>(
  captureDir: string,
  vendor: MeetingVendor
): MeetingEvidenceCaptureResult<TRow, TSpeaker> {
  if (!safeCaptureDirectory(captureDir)) {
    return { status: 'unmeasured', reason: 'capture directory is absent or unsafe' };
  }
  const manifestRead = readRegularNoFollow(
    resolve(captureDir, `${vendor}-meeting-evidence.json`),
    MAX_MEETING_EVIDENCE_MANIFEST_BYTES
  );
  if (manifestRead.status === 'absent') return { status: 'unmeasured', reason: 'manifest absent' };
  if (manifestRead.status === 'unsafe') {
    return { status: 'unmeasured', reason: 'manifest file is unsafe or oversized' };
  }

  let manifestValue: unknown;
  try {
    manifestValue = JSON.parse(Buffer.from(manifestRead.bytes).toString('utf8')) as unknown;
  } catch {
    return { status: 'unmeasured', reason: 'manifest JSON is invalid' };
  }
  const checked = envelope(vendor, manifestValue);
  if (checked.status === 'invalid') return { status: 'unmeasured', reason: checked.reason };
  const { manifest } = checked;
  const maximumBytes: Record<ArtifactKey, number> = {
    rows: MAX_MEETING_ROWS_BYTES,
    speaker_frames: MAX_MEETING_SPEAKER_FRAMES_BYTES,
    speakers: MAX_MEETING_SPEAKERS_BYTES,
  };
  const artifactBytes: ArtifactBytes = {};
  for (const key of ARTIFACT_KEYS) {
    const artifact = manifest.artifacts[key];
    const read = readRegularNoFollow(
      resolve(captureDir, artifact.file),
      maximumBytes[key],
      artifact.bytes
    );
    if (read.status !== 'read') {
      return { status: 'unmeasured', reason: 'capture artifact is absent or unsafe' };
    }
    artifactBytes[artifact.file] = read.bytes;
  }
  return verifyMeetingEvidenceCaptureData<TRow, TSpeaker>(vendor, manifest, artifactBytes);
}

/**
 * The per-final vendor diarization-label sidecar for the generation `manifest`
 * describes, when that generation wrote one.
 *
 * Additive and loading-only: every capture generated before
 * `write_final_labels_sidecar` existed has no such file, and this returns
 * `absent` for exactly that case — the file is not there. Anything else that
 * stops the labels from being usable (an unsafe capture directory, an
 * unreadable or oversized file, invalid JSON, a shape failure, or a label
 * count that disagrees with `manifest.counts.finals`) returns `malformed`
 * with a reason instead, so "this capture predates the sidecar" and "the
 * sidecar exists and cannot be trusted" are never the same answer — the
 * gap this project has paid for before, a green scorer that measured
 * nothing because its evidence was silently missing.
 *
 * Deliberately not folded into `verifyMeetingEvidenceCaptureData`/`envelope`:
 * this file is not listed in the manifest's own exact `artifacts` key set
 * (see `write_final_labels_sidecar` for why), so it is read as an
 * independent, best-effort sibling rather than through the strict
 * schema-versioned envelope every other artifact goes through.
 */
export function loadFinalLabels(
  captureDir: string,
  vendor: MeetingVendor,
  manifest: Pick<MeetingEvidenceManifest, 'generation_id' | 'counts'>
): FinalLabelsResult {
  if (!safeCaptureDirectory(captureDir)) {
    return { status: 'malformed', reason: 'capture directory is absent or unsafe' };
  }
  if (!/^[0-9a-f]{32}$/.test(manifest.generation_id)) {
    return { status: 'malformed', reason: 'unsafe generation id' };
  }
  const file = generationFile(vendor, manifest.generation_id, 'final-labels');
  const read = readRegularNoFollow(resolve(captureDir, file), MAX_MEETING_FINAL_LABELS_BYTES);
  if (read.status === 'absent') return { status: 'absent' };
  if (read.status === 'unsafe') {
    return { status: 'malformed', reason: 'sidecar file is unsafe or oversized' };
  }
  const parsed = parseArray(read.bytes);
  if (!parsed) return { status: 'malformed', reason: 'sidecar JSON is invalid' };
  if (parsed.length > MAX_FINAL_LABEL_ENTRIES) {
    return { status: 'malformed', reason: 'sidecar entry count exceeds the bound' };
  }
  if (!parsed.every((entry) => validFinalLabelEntry(entry))) {
    return { status: 'malformed', reason: 'sidecar entry shape is invalid' };
  }
  if (parsed.length !== manifest.counts.finals) {
    return {
      status: 'malformed',
      reason: 'sidecar entry count does not match the manifest final count',
    };
  }
  return { status: 'present', labels: parsed as FinalLabelEntry[] };
}

function barrierMeasured(manifest: MeetingEvidenceManifest): boolean {
  const barrier = manifest.event_delivery_barrier;
  if (
    barrier.event !== EVIDENCE_BARRIER_EVENT ||
    barrier.sentinel !== EVIDENCE_BARRIER_SENTINEL ||
    !barrier.stream_joined ||
    !barrier.observed_after_join ||
    !Number.isSafeInteger(barrier.sequence)
  ) {
    return false;
  }
  const barriers = manifest.events.filter((event) => event.kind === 'barrier');
  if (barriers.length !== 1) return false;
  const sequence = barrier.sequence as number;
  const event = manifest.events[sequence];
  return (
    event?.kind === 'barrier' &&
    event.sequence === sequence &&
    !manifest.events
      .slice(sequence + 1)
      .some((later) => later.kind === 'partial' || later.kind === 'final')
  );
}

function correlatedHandoff(
  partial: MeetingEvidenceEvent,
  finalEvent: MeetingEvidenceEvent
): boolean {
  const partialTokens = partial.text_tokens ?? [];
  const finalTokens = finalEvent.text_tokens ?? [];
  if (
    partial.kind !== 'partial' ||
    finalEvent.kind !== 'final' ||
    !partial.turn_key ||
    partial.turn_key !== finalEvent.turn_key ||
    partialTokens.length === 0 ||
    finalTokens.length === 0 ||
    finalEvent.elapsed_ms < partial.elapsed_ms ||
    finalEvent.elapsed_ms - partial.elapsed_ms > MAX_PARTIAL_FINAL_HANDOFF_MS
  ) {
    return false;
  }
  let prefix = 0;
  while (partialTokens[prefix] && partialTokens[prefix] === finalTokens[prefix]) prefix++;
  const remaining = new Map<string, number>();
  for (const token of finalTokens) remaining.set(token, (remaining.get(token) ?? 0) + 1);
  let overlap = 0;
  for (const token of partialTokens) {
    const count = remaining.get(token) ?? 0;
    if (count > 0) {
      overlap++;
      remaining.set(token, count - 1);
    }
  }
  const shorter = Math.min(partialTokens.length, finalTokens.length);
  const needed = Math.min(shorter, 2);
  return prefix >= needed || (overlap >= needed && overlap * 3 >= Math.max(1, shorter) * 2);
}

export function recomputeLateAttributions(rows: unknown[][]): number {
  const previous = new Map<string, string | null>();
  let transitions = 0;
  for (const frame of rows) {
    if (!Array.isArray(frame)) continue;
    for (const raw of frame) {
      if (!isRecord(raw) || typeof raw.id !== 'string') continue;
      const owner =
        typeof raw.owner_id === 'string'
          ? raw.owner_id
          : typeof raw.speaker_id === 'string'
            ? raw.speaker_id
            : null;
      if (previous.has(raw.id)) {
        const before = previous.get(raw.id) ?? null;
        if (before !== owner && (before === null || owner !== null)) transitions++;
      }
      previous.set(raw.id, owner);
    }
  }
  return transitions;
}

function stableRowMembership(capture: VerifiedMeetingEvidenceCapture): boolean {
  const rawMembership = new Map<string, string>();
  let observedRows = 0;
  for (const frame of capture.rows) {
    for (const raw of frame) {
      if (!isRecord(raw) || typeof raw.id !== 'string' || !isBoundedString(raw.turn_key)) {
        return false;
      }
      if (rawMembership.has(raw.id) && rawMembership.get(raw.id) !== raw.turn_key) return false;
      rawMembership.set(raw.id, raw.turn_key);
      observedRows++;
    }
  }
  if (observedRows === 0) return false;

  const scrubbedMembership = new Map<string, string>();
  for (const membership of capture.manifest.row_memberships) {
    if (scrubbedMembership.has(membership.row_token)) return false;
    scrubbedMembership.set(membership.row_token, membership.turn_key);
  }
  if (scrubbedMembership.size === 0) return false;
  const finals = capture.manifest.events.filter((event) => event.kind === 'final');
  return (
    finals.length > 0 &&
    finals.every(
      (event) =>
        !!event.row_token &&
        !!event.turn_key &&
        scrubbedMembership.get(event.row_token) === event.turn_key
    )
  );
}

export function evidenceCapability(
  capture: VerifiedMeetingEvidenceCapture | null,
  lane: EvidenceLane
): EvidenceCapability {
  if (!capture) return { measurable: false, reason: 'verified fresh capture absent' };
  const { manifest, rows, speakerFrames } = capture;
  const declared = manifest.capabilities[lane];
  if (!declared?.measurable) {
    return { measurable: false, reason: `${lane} capability is unmeasured by the producer` };
  }
  if (manifest.events_truncated || manifest.dropped_events > 0 || manifest.invalid_payloads > 0) {
    return { measurable: false, reason: 'ledger is incomplete or rejected payload evidence' };
  }
  if (lane === 'boundary_pipeline_observability') {
    const counts = manifest.boundary_pipeline;
    if (
      manifest.schema_version !== 2 ||
      manifest.vendor !== 'soniox' ||
      !validBoundaryPipeline(counts) ||
      !boundaryPipelineTerminal(counts) ||
      !barrierMeasured(manifest)
    ) {
      return { measurable: false, reason: 'terminal Soniox boundary accounting is not proven' };
    }
  } else if (lane === 'partial_to_final_handoff') {
    if (!barrierMeasured(manifest))
      return { measurable: false, reason: 'event barrier unmeasured' };
    const handoff = manifest.events.some((partial, index) =>
      manifest.events.slice(index + 1).some((finalEvent) => correlatedHandoff(partial, finalEvent))
    );
    if (!handoff) return { measurable: false, reason: 'no keyed correlated handoff' };
  } else if (lane === 'late_attribution') {
    const transitions = recomputeLateAttributions(rows);
    if (transitions <= 0 || transitions !== manifest.counts.late_attributions) {
      return {
        measurable: false,
        reason: 'row artifacts do not prove the declared transition count',
      };
    }
  } else if (lane === 'displayed_unknown_dwell') {
    if (rows.length < 2 || rows.length !== speakerFrames.length) {
      return { measurable: false, reason: 'row and roster frame artifacts are not aligned' };
    }
  } else if (
    manifest.counts.finals <= 0 ||
    !barrierMeasured(manifest) ||
    !stableRowMembership(capture)
  ) {
    return { measurable: false, reason: 'stable keyed final/row membership is not proven' };
  }
  return { measurable: true, reason: 'verified capture independently proves this lane' };
}
