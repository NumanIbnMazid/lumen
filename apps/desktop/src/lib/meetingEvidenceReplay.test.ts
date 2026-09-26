import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import {
  type CapturedTranscriptRow,
  EVIDENCE_BARRIER_EVENT,
  EVIDENCE_BARRIER_SENTINEL,
  MEETING_FIXTURE_ID,
  MEETING_FIXTURE_PCM_SHA256,
  type MeetingEvidenceManifest,
  artifactEvidence,
  verifyMeetingEvidenceCaptureData,
} from './meetingEvidenceCapture.testSupport.js';
import {
  type HeadlessMeetingReplayManifest,
  REPLAY_ARTIFACT_KEYS,
  REPLAY_LIMITATIONS,
  recoverMeetingReplayInput,
  replayHash,
  reserveReplayDestination,
  verifyHeadlessMeetingReplayData,
  writeReplayFile,
} from './meetingEvidenceReplay.testSupport.js';
const encode = (value: unknown): Uint8Array => Buffer.from(JSON.stringify(value));
function originalFixture(twoFinals = false) {
  const generation = 'a'.repeat(32);
  const row: CapturedTranscriptRow & { confidence: number | null; created_at: number } = {
    id: 'row-original',
    confidence: null,
    created_at: 0,
    meeting_id: 'public-unit',
    start_ms: 0,
    end_ms: 200,
    text: 'Hello world.',
    language: 'en',
    speaker_id: null,
    speaker_updated_at: null,
    speaker_update_reason: null,
    turn_key: 'turn-unit',
  };
  const rows = Array.from({ length: 502 }, () => [{ ...row }]);
  const rosters = Array.from({ length: 502 }, () => []);
  const manifest: MeetingEvidenceManifest = {
    schema_version: 2,
    vendor: 'speechmatics',
    generation_id: generation,
    fixture: {
      id: MEETING_FIXTURE_ID,
      pcm_sha256: MEETING_FIXTURE_PCM_SHA256,
      sample_format: 'pcm_s16le',
      sample_rate_hz: 16000,
      channels: 1,
      samples: 1920000,
      duration_ms: 120000,
    },
    events_truncated: false,
    invalid_payloads: 0,
    dropped_events: 0,
    event_delivery_barrier: {
      event: EVIDENCE_BARRIER_EVENT,
      sentinel: EVIDENCE_BARRIER_SENTINEL,
      stream_joined: true,
      observed_after_join: true,
      sequence: 503,
    },
    artifacts: {
      rows: artifactEvidence(`speechmatics-meeting-${generation}-rows.json`, encode(rows), 502),
      speaker_frames: artifactEvidence(
        `speechmatics-meeting-${generation}-speaker-frames.json`,
        encode(rosters),
        502
      ),
      speakers: artifactEvidence(`speechmatics-meeting-${generation}-speakers.json`, encode([]), 1),
    },
    counts: {
      events: 504,
      partials: 0,
      finals: 1,
      frames: 502,
      late_attributions: 0,
    },
    capabilities: Object.fromEntries(
      [
        'partial_to_final_handoff',
        'late_attribution',
        'displayed_unknown_dwell',
        'asr_recalled_short_interjection_ownership',
        'provider_boundary_evidence',
        'local_acoustic_evidence',
        'stable_turn_membership',
        'boundary_pipeline_observability',
      ].map((key) => [key, { measurable: false, reason: 'unit fixture only' }])
    ) as unknown as MeetingEvidenceManifest['capabilities'],
    boundary_pipeline: null,
    row_memberships: [{ row_token: 'r0001', turn_key: 't0001' }],
    events: [
      {
        sequence: 0,
        elapsed_ms: 200,
        kind: 'final',
        start_ms: 0,
        end_ms: 200,
        text_tokens: ['w0001', 'w0002'],
        text_truncated: false,
        row_token: 'r0001',
        turn_key: 't0001',
        provider_turn_token: 'p0001',
      },
      ...Array.from({ length: 502 }, (_, index) => ({
        sequence: index + 1,
        elapsed_ms: (index + 1) * 240,
        kind: 'frame',
        frame_index: index,
      })),
      { sequence: 503, elapsed_ms: 121000, kind: 'barrier' },
    ],
  };
  if (twoFinals) {
    const second = {
      ...row,
      id: 'row-second',
      start_ms: 260,
      end_ms: 300,
      text: 'Another voice.',
      turn_key: 'turn-second',
    };
    for (let index = 1; index < rows.length; index++) rows[index]?.push({ ...second });
    manifest.events.splice(2, 0, {
      sequence: 2,
      elapsed_ms: 300,
      kind: 'final',
      start_ms: 260,
      end_ms: 300,
      text_tokens: ['w0003', 'w0004'],
      text_truncated: false,
      row_token: 'r0002',
      turn_key: 't0002',
      provider_turn_token: 'p0002',
    });
    manifest.events.forEach((event, index) => {
      event.sequence = index;
    });
    manifest.event_delivery_barrier.sequence = 504;
    manifest.counts.events = 505;
    manifest.counts.finals = 2;
    manifest.row_memberships.push({ row_token: 'r0002', turn_key: 't0002' });
    manifest.artifacts.rows = artifactEvidence(manifest.artifacts.rows.file, encode(rows), 502);
  }
  const sourceBytes = {
    [manifest.artifacts.rows.file]: encode(rows),
    [manifest.artifacts.speaker_frames.file]: encode(rosters),
    [manifest.artifacts.speakers.file]: encode([]),
  };
  const result = verifyMeetingEvidenceCaptureData<CapturedTranscriptRow>(
    'speechmatics',
    manifest,
    sourceBytes
  );
  if (result.status !== 'verified') throw new Error(result.reason);
  return { source: result.capture, sourceBytes, row, rows, rosters };
}
function headlessFixture(twoFinals = false) {
  const original = originalFixture(twoFinals);
  const sourceManifest = encode(original.source.manifest);
  const input = recoverMeetingReplayInput(original.source, replayHash(sourceManifest));
  const models = { embedding: '1'.repeat(64), segmentation: '2'.repeat(64) };
  const inputBytes = encode(input);
  const trace = {
    input_sha256: replayHash(inputBytes),
    pcm_sha256: MEETING_FIXTURE_PCM_SHA256,
    model_sha256: models,
    frames: input.frames.map((frame, index) => ({
      input_ms: frame.input_ms,
      source_elapsed_ms: frame.source_elapsed_ms,
      wall_elapsed_ms: index,
      receipts: (original.rows[index] ?? []).map((row) => ({
        row_id: row.id,
        speaker_id: row.speaker_id,
        speaker_update_reason: row.speaker_update_reason,
        turn_key: row.turn_key,
        local_candidate_result: 'unavailable',
      })),
    })),
    final_receipts: input.finals.map((finalEvent, index) => ({
      source_sequence: finalEvent.sequence,
      source_elapsed_ms: finalEvent.source_elapsed_ms,
      insertion_index: index,
      before_frame: finalEvent.before_frame,
      source_row: finalEvent.row,
      inserted_row: {
        ...original.row,
        ...finalEvent.row,
        id: index === 0 ? 'row-original' : 'row-second',
        turn_key: index === 0 ? 'turn-unit' : 'turn-second',
      },
      replay_row_id: index === 0 ? 'row-original' : 'row-second',
      input_ms: Math.min(finalEvent.before_frame * 240, 120000),
      provider_token: finalEvent.provider_token,
    })),
    barrier: {
      kind: 'headless-input-and-acoustic-drained-v1',
      acoustic_drained: true,
      finals_consumed: input.finals.length,
    },
  };
  const manifest: HeadlessMeetingReplayManifest = {
    schema_version: 3,
    lane: 'headless_replay',
    vendor: 'speechmatics',
    generation_id: 'b'.repeat(32),
    limitations: REPLAY_LIMITATIONS,
    artifacts: {} as HeadlessMeetingReplayManifest['artifacts'],
    execution: {
      git_head: 'a'.repeat(40),
      tracked_diff_sha256: '0'.repeat(64),
      engine_source_sha256: '3'.repeat(64),
      pcm_sha256: MEETING_FIXTURE_PCM_SHA256,
      model_sha256: models,
      clock: 'production_local_context_clock',
      local_first: true,
    },
  };
  const values = {
    rows: encode(original.rows),
    speaker_frames: encode(original.rosters),
    speakers: encode([]),
    input: inputBytes,
    trace: encode(trace),
    source_manifest: sourceManifest,
    source_rows: encode(original.rows),
    source_speaker_frames: encode(original.rosters),
    source_speakers: encode([]),
  };
  const bytes: Record<string, Uint8Array> = {};
  for (const key of REPLAY_ARTIFACT_KEYS) {
    const file = `speechmatics-replay-${manifest.generation_id}-${key}.json`;
    bytes[file] = values[key];
    manifest.artifacts[key] = {
      file,
      bytes: values[key].length,
      sha256: replayHash(values[key]),
    };
  }
  return { manifest, bytes, original };
}
describe('explicit free replay evidence', () => {
  it('retains source-final receipts and only the explicit headless loader accepts it', () => {
    const { manifest, bytes } = headlessFixture();
    expect(verifyHeadlessMeetingReplayData('speechmatics', manifest, bytes).status).toBe(
      'verified_headless'
    );
    expect(verifyMeetingEvidenceCaptureData('speechmatics', manifest, bytes).status).toBe(
      'unmeasured'
    );
    expect(
      verifyMeetingEvidenceCaptureData('speechmatics', { ...manifest, schema_version: 2 }, bytes)
        .status
    ).toBe('unmeasured');
  });
  it('refuses omitted original evidence, altered source hashes and added live capability claims', () => {
    for (const mutation of ['missing', 'tamper', 'claim']) {
      const { manifest, bytes } = headlessFixture();
      if (mutation === 'missing') delete bytes[manifest.artifacts.source_manifest.file];
      if (mutation === 'tamper') bytes[manifest.artifacts.source_rows.file] = encode([]);
      if (mutation === 'claim')
        Object.assign(manifest, {
          event_delivery_barrier: { stream_joined: true },
        });
      expect(verifyHeadlessMeetingReplayData('speechmatics', manifest, bytes).status).toBe(
        'unmeasured'
      );
    }
  });
  it.each(['missing-final', 'unknown-insert-id', 'wrong-frame-clock', 'invented-frame-owner'])(
    'refuses rehashed but invalid execution receipts: %s',
    (mutation) => {
      const { manifest, bytes } = headlessFixture();
      const artifact = manifest.artifacts.trace;
      const trace = JSON.parse(Buffer.from(bytes[artifact.file] ?? []).toString()) as {
        final_receipts?: { replay_row_id: string }[];
        frames: { input_ms: number; receipts: { speaker_id: string | null }[] }[];
      };
      if (mutation === 'missing-final') Reflect.deleteProperty(trace, 'final_receipts');
      if (mutation === 'unknown-insert-id' && trace.final_receipts?.[0])
        trace.final_receipts[0].replay_row_id = 'never-in-output';
      if (mutation === 'wrong-frame-clock' && trace.frames[0]) trace.frames[0].input_ms += 240;
      if (mutation === 'invented-frame-owner' && trace.frames[0]?.receipts[0])
        trace.frames[0].receipts[0].speaker_id = 'invented-owner';
      const updated = encode(trace);
      bytes[artifact.file] = updated;
      artifact.bytes = updated.length;
      artifact.sha256 = replayHash(updated);
      expect(verifyHeadlessMeetingReplayData('speechmatics', manifest, bytes).status).toBe(
        'unmeasured'
      );
    }
  );
  it('refuses rebinding two original finals to an existing returned ID', () => {
    const { manifest, bytes } = headlessFixture(true);
    const artifact = manifest.artifacts.trace;
    const trace = JSON.parse(Buffer.from(bytes[artifact.file] ?? []).toString()) as {
      final_receipts: { replay_row_id: string }[];
    };
    for (const receipt of trace.final_receipts) receipt.replay_row_id = 'row-original';
    const changed = encode(trace);
    bytes[artifact.file] = changed;
    artifact.bytes = changed.length;
    artifact.sha256 = replayHash(changed);
    expect(verifyHeadlessMeetingReplayData('speechmatics', manifest, bytes).status).toBe(
      'unmeasured'
    );
  });
  it.each(['source_row', 'insertion_index', 'before_frame', 'source_sequence'])(
    'refuses a rehashed wrong input binding: %s',
    (field) => {
      const { manifest, bytes } = headlessFixture(true);
      const artifact = manifest.artifacts.trace;
      const trace = JSON.parse(Buffer.from(bytes[artifact.file] ?? []).toString()) as {
        final_receipts: Record<string, unknown>[];
      };
      const second = trace.final_receipts[1];
      if (!second) throw new Error('second insertion fixture absent');
      second[field] =
        field === 'source_row'
          ? { start_ms: 0, end_ms: 200, text: 'Hello world.', language: 'en', confidence: null }
          : 0;
      const changed = encode(trace);
      bytes[artifact.file] = changed;
      artifact.bytes = changed.length;
      artifact.sha256 = replayHash(changed);
      expect(verifyHeadlessMeetingReplayData('speechmatics', manifest, bytes).status).toBe(
        'unmeasured'
      );
    }
  );
  it('retains a genuinely duplicated engine return as a conservation issue with distinct input bindings', () => {
    const { manifest, bytes } = headlessFixture(true);
    const artifact = manifest.artifacts.trace;
    const trace = JSON.parse(Buffer.from(bytes[artifact.file] ?? []).toString()) as {
      final_receipts: { replay_row_id: string; inserted_row: Record<string, unknown> }[];
    };
    const first = trace.final_receipts[0];
    const second = trace.final_receipts[1];
    if (!first || !second) throw new Error('two insertion fixtures required');
    second.replay_row_id = first.replay_row_id;
    second.inserted_row = { ...first.inserted_row };
    const changed = encode(trace);
    bytes[artifact.file] = changed;
    artifact.bytes = changed.length;
    artifact.sha256 = replayHash(changed);
    const result = verifyHeadlessMeetingReplayData('speechmatics', manifest, bytes);
    expect(result.status).toBe('verified_headless');
    if (result.status === 'verified_headless')
      expect(
        result.replay.conservation.issues.some(
          (issue) => issue.kind === 'engine_returned_duplicate_id'
        )
      ).toBe(true);
  });
  it('reports duplicated output multiplicity without rejecting the evidence', () => {
    const { manifest, bytes } = headlessFixture();
    for (const key of ['rows', 'trace'] as const) {
      const artifact = manifest.artifacts[key];
      const value = JSON.parse(
        Buffer.from(bytes[artifact.file] ?? []).toString()
      ) as unknown[][] & { frames: { receipts: unknown[] }[] };
      const items = key === 'rows' ? value[2] : value.frames[2]?.receipts;
      if (!items?.[0]) throw new Error('output row fixture absent');
      items.push(structuredClone(items[0]));
      const changed = encode(value);
      bytes[artifact.file] = changed;
      artifact.bytes = changed.length;
      artifact.sha256 = replayHash(changed);
    }
    const result = verifyHeadlessMeetingReplayData('speechmatics', manifest, bytes);
    expect(result.status).toBe('verified_headless');
    if (result.status === 'verified_headless')
      expect(
        result.replay.conservation.issues.some((issue) => issue.kind === 'output_duplicate_row_id')
      ).toBe(true);
  });
  it('reports an engine row disappearing after insertion without rejecting the evidence', () => {
    const { manifest, bytes } = headlessFixture();
    for (const key of ['rows', 'trace'] as const) {
      const artifact = manifest.artifacts[key];
      const value = JSON.parse(
        Buffer.from(bytes[artifact.file] ?? []).toString()
      ) as unknown[][] & { frames: { receipts: unknown[] }[] };
      if (key === 'rows') value[501] = [];
      else {
        const frame = value.frames[501];
        if (frame) frame.receipts = [];
      }
      const changed = encode(value);
      bytes[artifact.file] = changed;
      artifact.bytes = changed.length;
      artifact.sha256 = replayHash(changed);
    }
    const result = verifyHeadlessMeetingReplayData('speechmatics', manifest, bytes);
    expect(result.status).toBe('verified_headless');
    if (result.status === 'verified_headless')
      expect(
        result.replay.conservation.issues.some(
          (issue) => issue.kind === 'returned_row_absent_from_frame'
        )
      ).toBe(true);
  });
  it.each(['text', 'start_ms'])(
    'preserves an explicit conservation diagnostic for an engine output %s change',
    (field) => {
      const { manifest, bytes } = headlessFixture();
      const artifact = manifest.artifacts.rows;
      const frames = JSON.parse(Buffer.from(bytes[artifact.file] ?? []).toString()) as Record<
        string,
        unknown
      >[][];
      for (const frame of frames)
        for (const row of frame) row[field] = field === 'text' ? 'changed output' : -100;
      const changed = encode(frames);
      bytes[artifact.file] = changed;
      artifact.bytes = changed.length;
      artifact.sha256 = replayHash(changed);
      const result = verifyHeadlessMeetingReplayData('speechmatics', manifest, bytes);
      expect(result.status).toBe('verified_headless');
      if (result.status === 'verified_headless')
        expect(result.replay).toHaveProperty('conservation.status', 'changed');
    }
  );
  it('refuses a normal source-tree destination and a symlink ancestor before writing', () => {
    const repository = execFileSync('git', ['rev-parse', '--show-toplevel']).toString().trim();
    // The ignored scratch root is absent from a clean checkout (CI, ci:parity).
    mkdirSync(join(repository, '.qa-fixtures'), { recursive: true });
    const scratch = mkdtempSync(join(repository, '.qa-fixtures/replay-policy-unit-'));
    const ordinary = join(repository, `replay-policy-outside-${scratch.split('-').at(-1)}`);
    try {
      expect(() => reserveReplayDestination(ordinary)).toThrow();
      expect(existsSync(ordinary)).toBe(false);
      const real = join(scratch, 'real');
      mkdirSync(real);
      const alias = join(scratch, 'alias');
      symlinkSync(real, alias, 'dir');
      expect(() => reserveReplayDestination(join(alias, 'generation'))).toThrow();
      expect(existsSync(join(real, 'generation'))).toBe(false);
    } finally {
      rmSync(scratch, { recursive: true, force: true });
      rmSync(ordinary, { recursive: true, force: true });
    }
  });
  it('excludes later child rows and refuses ambiguous or missing original versions', () => {
    const { source, row } = originalFixture();
    source.rows[20]?.push({ ...row, id: 'child', end_ms: 100, text: 'Hello' });
    expect(recoverMeetingReplayInput(source, '0'.repeat(64)).finals).toHaveLength(1);
    source.rows[21]?.push({
      ...row,
      id: 'ambiguous-child',
      text: 'Another sentence.',
    });
    expect(() => recoverMeetingReplayInput(source, '0'.repeat(64))).toThrow(
      'ambiguous source/child'
    );
    source.rows = [[{ ...row, end_ms: 100 }]];
    expect(() => recoverMeetingReplayInput(source, '0'.repeat(64))).toThrow('missing or ambiguous');
  });
  it('refuses truncated or conflicting text receipts and duplicate final intervals', () => {
    const { source } = originalFixture();
    const finalEvent = source.manifest.events[0];
    if (!finalEvent) throw new Error('fixture final absent');
    finalEvent.text_truncated = true;
    expect(() => recoverMeetingReplayInput(source, '0'.repeat(64))).toThrow('complete receipt');
    finalEvent.text_truncated = false;
    finalEvent.text_tokens = ['w0001', 'w0001'];
    expect(() => recoverMeetingReplayInput(source, '0'.repeat(64))).toThrow('bijection');
    finalEvent.text_tokens = ['w0001', 'w0002'];
    source.manifest.events.splice(1, 0, { ...finalEvent });
    expect(() => recoverMeetingReplayInput(source, '0'.repeat(64))).toThrow('duplicate final');
  });
  it('refuses an existing destination and preserves the first immutable artifact', () => {
    const repository = execFileSync('git', ['rev-parse', '--show-toplevel']).toString().trim();
    mkdirSync(join(repository, '.qa-fixtures'), { recursive: true });
    const root = mkdtempSync(join(repository, '.qa-fixtures/lumen-replay-unit-'));
    try {
      const destination = join(root, 'new-generation');
      reserveReplayDestination(destination);
      expect(() => reserveReplayDestination(destination)).toThrow();
      const artifact = join(destination, 'receipt.json');
      writeReplayFile(artifact, encode({ original: true }));
      expect(() => writeReplayFile(artifact, encode({ replacement: true }))).toThrow();
      expect(JSON.parse(readFileSync(artifact, 'utf8'))).toEqual({
        original: true,
      });
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });
});
