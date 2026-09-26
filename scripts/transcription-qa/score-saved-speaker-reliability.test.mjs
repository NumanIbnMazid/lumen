import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { test } from 'node:test';
import { checkLimits, scoreSavedSpeakerReliability } from './score-speaker-reliability.mjs';

const hash = (bytes) => createHash('sha256').update(bytes).digest('hex');
function inputs(mode = 'heldout') {
  const manifest = {
    id: 'saved-test',
    sampleRate: 1000,
    samples: 2500,
    cleanPcmSha256: 'a'.repeat(64),
    adversePcmSha256: 'b'.repeat(64),
    enrollment: ['A', 'B'].map((speaker) => ({
      speaker,
      pcmSha256: 'c'.repeat(64),
      sourceStart: 0,
      sourceEnd: 4000,
    })),
    turns: [
      { speaker: 'A', startSample: 0, endSample: 1000 },
      { speaker: 'B', startSample: 1000, endSample: 2000 },
      { speaker: 'E', startSample: 2000, endSample: 2500 },
    ],
  };
  const manifestBytes = JSON.stringify(manifest);
  const truth = manifest.turns.map((t) => ({
    speaker: t.speaker,
    start: t.startSample / 1000,
    end: t.endSample / 1000,
  }));
  const truthBytes = JSON.stringify(truth);
  const rows = truth.map((t, i) => ({
    row: i,
    start_ms: t.start * 1000,
    end_ms: t.end * 1000,
    speaker: i + 1,
  }));
  const speakers = rows.map((r) => ({
    speaker: r.speaker,
    profile_id: null,
    display_name: null,
    match_source: 'acoustic',
  }));
  const sourceCapture = {
    schema_version: 1,
    lane: 'headless_native_core',
    vendor: 'soniox',
    library_mode: 'none',
    fixture_id: manifest.id,
    manifest_sha256: hash(manifestBytes),
    truth_sha256: hash(truthBytes),
    variant: 'clean',
    clean_pcm_sha256: manifest.cleanPcmSha256,
    adverse_pcm_sha256: manifest.adversePcmSha256,
    input_samples: 2500,
    sample_rate: 1000,
    worker_started: true,
    embedder_loaded: true,
    acoustic_settled: true,
    sent_audio_ms: 2500,
    uplink_wire_audio_ms: 2500,
    dropped_audio_ms: 0,
    audio_origin_elapsed_ms: 0,
    enrollment: [],
    profile_truth: {},
    profile_display_names: {},
    snapshots: [{ elapsed_ms: 0, rows: [], ui_speakers: [] }],
    final_snapshot: { elapsed_ms: 3000, rows, ui_speakers: speakers },
  };
  const sourceCaptureBytes = JSON.stringify(sourceCapture);
  const saved = {
    schema_version: 1,
    lane: 'offline_saved_acoustic_attribution',
    source_capture_sha256: hash(sourceCaptureBytes),
    source_vendor: sourceCapture.vendor,
    source_library_mode: sourceCapture.library_mode,
    fixture_id: manifest.id,
    variant: 'clean',
    library_mode: mode,
    manifest_sha256: hash(manifestBytes),
    truth_sha256: hash(truthBytes),
    embedding_model_sha256: 'd'.repeat(64),
    segmentation_model_sha256: 'e'.repeat(64),
    profiles: mode === 'none' ? [] : ['A', 'B'],
    enrollment:
      mode === 'none'
        ? []
        : manifest.enrollment.map((c) => ({
            profile_id: c.speaker,
            pcm_sha256: c.pcmSha256,
            source_start: c.sourceStart,
            source_end: c.sourceEnd,
            used_start: 0,
            used_end: 2000,
          })),
    rows: rows.map((r, i) => ({
      row: r.row,
      start_ms: r.start_ms,
      end_ms: r.end_ms,
      cluster: r.speaker,
      profile_id: mode === 'heldout' && i < 2 ? ['A', 'B'][i] : null,
      reason: 'acoustic_anchor',
    })),
  };
  return { saved, sourceCapture, sourceCaptureBytes, manifest, manifestBytes, truth, truthBytes };
}

test('saved scoring separates correct known identities and unseen rejection without live claims', () => {
  const result = scoreSavedSpeakerReliability(inputs());
  assert.equal(result.terminal.known.correctMs, 2000);
  assert.equal(result.terminal.unseen.rejectedMs, 500);
  assert.equal(result.terminal.anonymous.correctMs, 2500);
  assert.equal(result.live, undefined);
  assert.throws(() => checkLimits(result, { 'live.knownTurnsNotSettled': 0 }));
});

test('replay library mode is independent of source mode, while none cannot carry enrollment', () => {
  const data = inputs('none');
  assert.equal(scoreSavedSpeakerReliability(data).terminal.noLibrary.unnamedUnlinkedMs, 2500);
  data.saved.enrollment = inputs().saved.enrollment;
  assert.throws(() => scoreSavedSpeakerReliability(data));
});

test('saved enrollment accepts Rust JSON key ordering but rejects altered evidence', () => {
  const data = inputs();
  data.saved.enrollment = data.saved.enrollment.map((clip) =>
    Object.fromEntries(Object.entries(clip).sort(([a], [b]) => a.localeCompare(b)))
  );
  assert.equal(scoreSavedSpeakerReliability(data).terminal.known.correctMs, 2000);
  data.saved.enrollment[0].used_end++;
  assert.throws(() => scoreSavedSpeakerReliability(data));
});

test('saved decisions still penalize wrong profiles, false unseen names and anonymous collapse', () => {
  const data = inputs();
  data.saved.rows[0].profile_id = 'B';
  data.saved.rows[2].profile_id = 'A';
  const result = scoreSavedSpeakerReliability(data);
  assert.equal(result.terminal.known.wrongNameMs, 1000);
  assert.equal(result.terminal.unseen.falseAcceptedMs, 500);
  const anonymous = inputs('none');
  for (const r of anonymous.saved.rows) r.cluster = 1;
  assert.equal(scoreSavedSpeakerReliability(anonymous).terminal.anonymous.correctMs, 1000);
});

test('saved scoring refuses source substitutions, unhealthy sources and changed rows', () => {
  for (const alter of [
    (d) => {
      d.sourceCaptureBytes += ' ';
    },
    (d) => {
      d.saved.rows.reverse();
    },
    (d) => {
      d.saved.rows[0].end_ms++;
    },
    (d) => {
      d.saved.rows[0].row = 9;
    },
    (d) => {
      d.saved.manifest_sha256 = 'f'.repeat(64);
    },
    (d) => {
      d.saved.embedding_model_sha256 = 'unbound';
    },
    (d) => {
      d.sourceCapture.acoustic_settled = false;
      d.sourceCaptureBytes = JSON.stringify(d.sourceCapture);
      d.saved.source_capture_sha256 = hash(d.sourceCaptureBytes);
    },
  ]) {
    const data = inputs();
    alter(data);
    assert.throws(() => scoreSavedSpeakerReliability(data));
  }
});

test('saved scoring refuses unbound truth and an unmeasured Soniox wire', () => {
  const missingTruth = { ...inputs(), truthBytes: undefined };
  assert.throws(() => scoreSavedSpeakerReliability(missingTruth));
  const noWire = inputs();
  noWire.sourceCapture.uplink_wire_audio_ms = null;
  noWire.sourceCaptureBytes = JSON.stringify(noWire.sourceCapture);
  noWire.saved.source_capture_sha256 = hash(noWire.sourceCaptureBytes);
  assert.throws(() => scoreSavedSpeakerReliability(noWire));
});
