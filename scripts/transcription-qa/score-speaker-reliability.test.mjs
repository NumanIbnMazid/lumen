import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { checkLimits, scoreSpeakerReliability } from './score-speaker-reliability.mjs';

const manifest = {
  id: 'test-fixture',
  samples: 2500,
  cleanPcmSha256: 'a'.repeat(64),
  adversePcmSha256: 'b'.repeat(64),
  sampleRate: 1000,
  enrollment: [{ speaker: 'A' }, { speaker: 'B' }],
  turns: [
    { speaker: 'A', startSample: 0, endSample: 1000 },
    { speaker: 'B', startSample: 1000, endSample: 2000 },
    { speaker: 'E', startSample: 2000, endSample: 2500 },
  ],
};
const speaker = (
  ordinal,
  profile = null,
  source = 'voice_library',
  name = profile ? `Synthetic ${profile}` : null
) => ({ speaker: ordinal, profile_id: profile, match_source: source, display_name: name });
const row = (ordinal, start, end, owner) => ({
  row: ordinal,
  start_ms: start,
  end_ms: end,
  speaker: owner,
});
const snapshot = (elapsed, rows = [], speakers = []) => ({
  elapsed_ms: elapsed,
  rows,
  ui_speakers: speakers,
  speakers,
});
function capture(final, snapshots = [snapshot(0)], origin = 0) {
  return {
    schema_version: 1,
    fixture_id: manifest.id,
    variant: 'clean',
    manifest_sha256: createHash('sha256').update(JSON.stringify(manifest)).digest('hex'),
    clean_pcm_sha256: manifest.cleanPcmSha256,
    adverse_pcm_sha256: manifest.adversePcmSha256,
    input_samples: manifest.samples,
    sample_rate: manifest.sampleRate,
    worker_started: true,
    embedder_loaded: true,
    acoustic_settled: true,
    sent_audio_ms: manifest.samples,
    dropped_audio_ms: 0,
    uplink_wire_audio_ms: null,
    lane: 'headless_native_core',
    audio_origin_elapsed_ms: origin,
    profile_truth: { A: 'A', B: 'B' },
    profile_display_names: { A: 'Synthetic A', B: 'Synthetic B' },
    snapshots,
    final_snapshot: final,
  };
}
const perfectRows = () => [row(0, 0, 1000, 1), row(1, 1000, 2000, 2), row(2, 2000, 2500, 3)];
const perfectRoster = () => [speaker(1, 'A'), speaker(2, 'B'), speaker(3, null, 'unknown')];
function score(data, options = {}) {
  const fixture = options.truth
    ? {
        ...manifest,
        turns: options.truth.map((turn) => ({
          speaker: turn.speaker,
          startSample: turn.start * manifest.sampleRate,
          endSample: turn.end * manifest.sampleRate,
        })),
      }
    : manifest;
  const manifestBytes = JSON.stringify(fixture);
  data.manifest_sha256 = createHash('sha256').update(manifestBytes).digest('hex');
  return scoreSpeakerReliability({ manifest: fixture, manifestBytes, capture: data, ...options });
}

test('correct names and unseen rejection are separate from anonymous one-to-one mapping', () => {
  const result = score(capture(snapshot(3000, perfectRows(), perfectRoster())));
  assert.equal(result.terminal.known.correctMs, 2000);
  assert.equal(result.terminal.unseen.rejectedMs, 500);
  assert.equal(result.terminal.anonymous.correctMs, 2500);
  assert.equal(result.terminal.anonymous.mappedClusterCount, 3);
  assert.equal(result.terminal.missingMs, 0);
});

function noLibrary(final, snapshots) {
  return {
    ...capture(final, snapshots),
    library_mode: 'none',
    enrollment: [],
    profile_truth: {},
    profile_display_names: {},
  };
}

test('no-library scores correct anonymous separation without enrollment failure metrics', () => {
  const result = score(
    noLibrary(snapshot(3000, perfectRows(), [speaker(1), speaker(2), speaker(3)]))
  );
  assert.equal(result.libraryMode, 'none');
  assert.equal(result.enrolledSpeakerCount, 0);
  assert.equal(result.terminal.anonymous.correctMs, 2500);
  assert.equal(result.terminal.noLibrary.unnamedUnlinkedMs, 2500);
  assert.equal(result.terminal.noLibrary.invalidIdentityMs, 0);
  assert.equal(result.terminal.known, undefined);
  assert.equal(result.terminal.unseen, undefined);
  assert.equal(result.live.knownTurnsUnresolved, undefined);
  assert.equal(result.live.perTurn[0].firstCorrectNameDelayMs, undefined);
  assert.equal(result.live.perTurn[0].firstUnnamedUnlinkedRowDelayMs, 3000);
  const serialized = JSON.parse(JSON.stringify(result));
  assert.equal(Object.hasOwn(serialized.terminal, 'known'), false);
  assert.equal(checkLimits(result, { 'terminal.noLibrary.invalidIdentityMs': 0 })[0].passed, true);
});

test('no-library rejection cannot hide collapsed speakers or missing transcript coverage', () => {
  const result = score(noLibrary(snapshot(3000, [row(0, 0, 2000, 1)], [speaker(1)])));
  assert.equal(result.terminal.noLibrary.unnamedUnlinkedMs, 2000);
  assert.equal(result.terminal.noLibrary.missingMs, 500);
  assert.equal(result.terminal.missingMs, 500);
  assert.equal(result.terminal.anonymous.correctMs, 1000);
  assert.equal(result.terminal.anonymous.confusedMs, 1000);
  assert.equal(result.terminal.anonymous.missingMappedSpeakerCount, 2);
  assert.equal(result.terminal.rows.summedRowMinoritySourceMs, 1000);
  assert.equal(result.live.unnamedUnlinkedTurnsUnresolved, 1);
});

test('no-library counts false names, profile-only links, and phantom roster names separately', () => {
  const roster = [
    speaker(1, null, 'unknown', 'Phantom'),
    speaker(2, 'B', 'voice_library', null),
    speaker(3),
    speaker(4, 'A'),
  ];
  const result = score(
    noLibrary(snapshot(3000, perfectRows(), roster), [
      snapshot(0),
      snapshot(1000, perfectRows(), roster),
    ])
  );
  assert.equal(result.terminal.anonymous.correctMs, 2500);
  assert.equal(result.terminal.noLibrary.falseNamedMs, 1000);
  assert.equal(result.terminal.noLibrary.profileAssignedMs, 1000);
  assert.equal(result.terminal.noLibrary.invalidIdentityMs, 2000);
  assert.equal(result.terminal.noLibrary.unexpectedNamedSpeakerCount, 2);
  assert.equal(result.terminal.noLibrary.unexpectedProfileSpeakerCount, 2);
  assert.equal(result.live.perTurn[0].falseNamedVisibleMs, 2000);
  assert.equal(result.live.perTurn[1].falseNamedVisibleMs, 0);
  assert.equal(result.live.perTurn[1].firstUnnamedUnlinkedRowDelayMs, null);
  assert.equal(
    checkLimits(result, { 'terminal.noLibrary.unexpectedNamedSpeakerCount': 0 })[0].passed,
    false
  );
});

test('no-library preserves fragmentation and does not reveal unconfirmed raw names', () => {
  const rows = [
    row(0, 0, 500, 1),
    row(1, 500, 1000, 4),
    row(2, 1000, 2000, 2),
    row(3, 2000, 2500, 3),
  ];
  const frame = snapshot(3000, rows, [
    speaker(1),
    speaker(2),
    speaker(3),
    speaker(4),
    speaker(5, 'A', 'provisional'),
  ]);
  frame.speakers = [speaker(1, 'A'), speaker(2, 'B'), speaker(3), speaker(4, 'A')];
  const result = score(noLibrary(frame));
  assert.equal(result.terminal.noLibrary.falseNamedMs, 0);
  assert.equal(result.terminal.noLibrary.unexpectedNamedSpeakerCount, 0);
  assert.equal(result.terminal.anonymous.visibleClusterCount, 4);
  assert.equal(result.terminal.perSpeaker[0].fragmentsBeyondOne, 1);
});

test('absent library mode preserves heldout behavior and unsupported modes fail closed', () => {
  const data = capture(snapshot(3000, perfectRows(), perfectRoster()));
  const legacy = score(data);
  const explicit = score({ ...data, library_mode: 'heldout' });
  assert.deepEqual(legacy, explicit);
  assert.equal(legacy.libraryMode, 'heldout');
  for (const mode of ['empty-ish', null, 0])
    assert.throws(() => score({ ...data, library_mode: mode }), /library mode/);
});

test('no-library captures must attest empty enrollment and profile maps', () => {
  const clean = noLibrary(snapshot(3000, perfectRows(), [speaker(1), speaker(2), speaker(3)]));
  for (const contradiction of [
    { enrollment: undefined },
    { enrollment: [{ profile_id: 'A' }] },
    { enrollment: {} },
    { profile_truth: { A: 'A' } },
    { profile_display_names: { A: 'Synthetic A' } },
    { profile_truth: [] },
    { profile_display_names: null },
  ])
    assert.throws(() => score({ ...clean, ...contradiction }), /empty enrollment and profile maps/);

  const relabeledHeldout = Object.freeze({
    ...capture(snapshot(3000, perfectRows(), perfectRoster())),
    enrollment: [{ profile_id: 'A' }, { profile_id: 'B' }],
    library_mode: 'none',
  });
  assert.throws(
    () =>
      scoreSpeakerReliability({
        manifest,
        manifestBytes: JSON.stringify(manifest),
        capture: relabeledHeldout,
      }),
    /empty enrollment and profile maps/
  );
});

test('a perfect anonymous mapping cannot forgive swapped enrolled names', () => {
  const roster = [speaker(1, 'B'), speaker(2, 'A'), speaker(3)];
  const result = score(capture(snapshot(3000, perfectRows(), roster)));
  assert.equal(result.terminal.anonymous.correctMs, 2500);
  assert.equal(result.terminal.known.correctMs, 0);
  assert.equal(result.terminal.known.wrongNameMs, 2000);
  assert.equal(result.terminal.known.wrongProfileMs, 2000);
  assert.equal(result.live.knownTurnsUnresolved, 2);
});

test('right profile with wrong visible name is still a wrong name', () => {
  const roster = [speaker(1, 'A', 'voice_library', 'Synthetic B'), speaker(2, 'B'), speaker(3)];
  const result = score(capture(snapshot(3000, perfectRows(), roster)));
  assert.equal(result.terminal.known.wrongNameMs, 1000);
  assert.equal(result.terminal.known.correctProfileMs, 2000);
});

test('scalar merged rows count the minority speaker and absent participants', () => {
  const result = score(capture(snapshot(3000, [row(0, 0, 2000, 1)], [speaker(1, 'A')])));
  assert.equal(result.terminal.sourceUtteranceMs, 2500);
  assert.equal(result.terminal.transcriptCoveredMs, 2000);
  assert.equal(result.terminal.missingMs, 500);
  assert.equal(result.terminal.known.wrongNameMs, 1000);
  assert.equal(result.terminal.rows.summedRowMinoritySourceMs, 1000);
  assert.equal(result.terminal.rows.mixedSpeakerCount, 1);
  assert.equal(result.terminal.anonymous.missingMappedSpeakerCount, 2);
});

test('unseen E is falsely accepted by a profile even without a visible name', () => {
  const roster = [speaker(1, 'A'), speaker(2, 'B'), speaker(3, 'A', 'voice_library', null)];
  const result = score(capture(snapshot(3000, perfectRows(), roster)));
  assert.equal(result.terminal.unseen.falseAcceptedMs, 500);
  assert.equal(result.terminal.unseen.rejectedMs, 0);
});

test('provisional raw names never count as public confirmed identities', () => {
  const frame = snapshot(3000, perfectRows(), [
    speaker(1, 'A', 'provisional'),
    speaker(2, 'B'),
    speaker(3),
  ]);
  frame.speakers = [speaker(1, 'A'), speaker(2, 'B'), speaker(3)];
  const result = score(capture(frame));
  assert.equal(result.terminal.known.unnamedMs, 1000);
  assert.equal(result.terminal.anonymous.provisionalMs, 1000);
  assert.equal(result.live.perTurn[0].firstCorrectNameDelayMs, null);
});

test('no cluster is different from unnamed or provisional cluster', () => {
  const rows = [row(0, 0, 1000, null), row(1, 1000, 2000, 2)];
  const result = score(capture(snapshot(3000, rows, [speaker(2, null, 'provisional')])));
  assert.equal(result.terminal.anonymous.noClusterMs, 1000);
  assert.equal(result.terminal.anonymous.provisionalMs, 1000);
  assert.equal(result.terminal.known.unnamedMs, 2000);
  assert.equal(result.terminal.unseen.missingMs, 500);
});

test('short unresolved turns retain null latency and snapshots measure dwell from audio onset', () => {
  const truth = [
    { speaker: 'A', start: 0, end: 1 },
    { speaker: 'B', start: 1, end: 1.2 },
  ];
  const a = [row(0, 0, 1000, 1)];
  const frames = [
    snapshot(0),
    snapshot(200, a, [speaker(1)]),
    snapshot(400, a, [speaker(1, 'B')]),
    snapshot(700, a, [speaker(1, 'A')]),
    snapshot(1000, a, [speaker(1, 'A')]),
  ];
  const result = score(capture(snapshot(1500, a, [speaker(1, 'A')]), frames, 100), { truth });
  const [first, short] = result.live.perTurn;
  assert.equal(first.firstCorrectNameDelayMs, 600);
  assert.equal(first.settledCorrectDelayMs, 600);
  assert.equal(first.absentMs, 100);
  assert.equal(first.unnamedVisibleMs, 200);
  assert.equal(first.wrongVisibleMs, 300);
  assert.equal(first.correctNameVisibleMs, 800);
  assert.equal(short.firstCorrectNameDelayMs, null);
  assert.equal(short.settledCorrectDelayMs, null);
  assert.equal(result.live.knownTurnsUnresolved, 1);
  assert.equal(first.stateTransitions, 2);
});

test('early correctness followed by a wrong name is not reported as settled', () => {
  const rows = [row(0, 0, 1000, 1)];
  const result = score(
    capture(snapshot(3000, rows, [speaker(1, 'B')]), [
      snapshot(0),
      snapshot(500, rows, [speaker(1, 'A')]),
    ])
  );
  assert.equal(result.live.perTurn[0].firstCorrectNameDelayMs, 500);
  assert.equal(result.live.perTurn[0].settledCorrectDelayMs, null);
  assert.equal(result.live.knownTurnsNotSettled, 2);
});

test('duplicate predicted and truth intervals never inflate source coverage', () => {
  const rows = [...perfectRows(), row(9, 0, 1000, 1), row(10, 200, 800, 1)];
  const truth = [
    { speaker: 'A', start: 0, end: 1 },
    { speaker: 'A', start: 0.2, end: 0.8 },
    { speaker: 'B', start: 1, end: 2 },
    { speaker: 'E', start: 2, end: 2.5 },
  ];
  const result = score(capture(snapshot(3000, rows, perfectRoster())), { truth });
  assert.equal(result.terminal.sourceUtteranceMs, 2500);
  assert.equal(result.terminal.transcriptCoveredMs, 2500);
  assert.equal(result.terminal.known.correctMs, 2000);
  assert.equal(result.terminal.anonymous.correctMs, 2500);
  assert.equal(result.terminal.duplicateRows, 1);
});

test('overlapping truth speakers both remain in the denominator', () => {
  const truth = [
    { speaker: 'A', start: 0, end: 1 },
    { speaker: 'B', start: 0.25, end: 0.75 },
  ];
  const result = score(capture(snapshot(3000, [row(0, 0, 1000, 1)], [speaker(1, 'A')])), { truth });
  assert.equal(result.terminal.sourceUtteranceMs, 1500);
  assert.equal(result.terminal.known.correctMs, 1000);
  assert.equal(result.terminal.known.wrongNameMs, 500);
  assert.equal(result.terminal.rows.summedRowMinoritySourceMs, 500);
});

test('extra clusters are not all mapped onto one participant', () => {
  const rows = [row(0, 0, 500, 1), row(1, 500, 1000, 4), ...perfectRows().slice(1)];
  const result = score(capture(snapshot(3000, rows, [...perfectRoster(), speaker(4, 'A')])));
  assert.equal(result.terminal.anonymous.extraVisibleClusterCount, 1);
  assert.equal(result.terminal.anonymous.confusedMs, 500);
  assert.equal(result.terminal.perSpeaker[0].fragmentsBeyondOne, 1);
});

test('missing public roster and mismatched profile truth fail rather than silently score raw identity', () => {
  const bad = capture(snapshot(3000));
  bad.final_snapshot.ui_speakers = undefined;
  assert.throws(() => score(bad), /public rows and roster/);
  const swapped = capture(snapshot(3000));
  swapped.profile_truth = { A: 'B', B: 'A' };
  assert.throws(() => score(swapped), /differs from fixture/);
});

test('reports contain no raw names, identifiers, transcript text, or paths; explicit limits fail honestly', () => {
  const data = capture(snapshot(3000, perfectRows(), perfectRoster()));
  data.snapshots[0].secret = '/private/recording transcript';
  data.final_snapshot.rows[0].text = 'secret transcript';
  const result = score(data);
  const serialized = JSON.stringify(result);
  for (const secret of ['Synthetic A', 'secret transcript', '/private/', 'profile_id']) {
    assert.equal(serialized.includes(secret), false);
  }
  assert.equal(checkLimits(result, { 'terminal.known.correctMs': 10 })[0].passed, false);
  assert.throws(() => checkLimits(result, { 'live.perTurn': 10 }), /numeric score/);
});

test('a conflicting duplicate owner does not hide behind a correct overlapping row', () => {
  const rows = [...perfectRows(), row(9, 0, 1000, 2)];
  const result = score(capture(snapshot(3000, rows, perfectRoster())));
  assert.equal(result.terminal.sourceUtteranceMs, 2500);
  assert.equal(result.terminal.transcriptCoveredMs, 2500);
  assert.equal(result.terminal.known.correctMs, 1000);
  assert.equal(result.terminal.known.wrongNameMs, 1000);
});

test('public-projection absence differs from explicitly provisional cluster', () => {
  const result = score(capture(snapshot(3000, perfectRows(), [speaker(2, 'B'), speaker(3)])));
  assert.equal(result.terminal.anonymous.unprojectedMs, 1000);
  assert.equal(result.terminal.anonymous.provisionalMs, 0);
  assert.equal(result.terminal.known.unnamedMs, 1000);
});

test('snapshot state is carried to a turn onset between observations', () => {
  const rows = [row(0, 0, 2000, 1)];
  const result = score(
    capture(snapshot(3000, rows, [speaker(1, 'A')]), [
      snapshot(0),
      snapshot(500, rows, [speaker(1, 'A')]),
      snapshot(1500, rows, [speaker(1, 'A')]),
    ])
  );
  assert.equal(result.live.perTurn[1].wrongVisibleMs, 2000);
  assert.equal(result.live.perTurn[1].absentMs, 0);
});

test('adverse inputs require their own truth and decreasing snapshot clocks fail', () => {
  const adverse = capture(snapshot(3000));
  adverse.variant = 'adverse';
  assert.throws(() => score(adverse), /adverse truth transform/);
  assert.throws(
    () => score(capture(snapshot(3000), [snapshot(500), snapshot(100)])),
    /must not decrease/
  );
});

test('an unseen hidden profile acceptance is not counted as a visibly wrong name', () => {
  const frame = snapshot(2300, [row(0, 2000, 2500, 3)], [speaker(3, 'A', 'voice_library', null)]);
  const result = score(
    capture(snapshot(3000, frame.rows, frame.ui_speakers), [snapshot(0), frame])
  );
  assert.equal(result.terminal.unseen.falseAcceptedMs, 500);
  assert.equal(result.live.perTurn[2].wrongVisibleMs, 0);
  assert.equal(result.live.perTurn[2].unnamedVisibleMs, 700);
  assert.equal(result.live.perTurn[2].firstCorrectRejectionDelayMs, null);
});

test('CLI writes scrubbed scores and exits nonzero for a failed explicit limit', () => {
  const directory = mkdtempSync(join(tmpdir(), 'speaker-score-'));
  try {
    const files = Object.fromEntries(
      ['capture', 'manifest', 'limits', 'out'].map((name) => [
        name,
        join(directory, `${name}.json`),
      ])
    );
    writeFileSync(
      files.capture,
      JSON.stringify(
        capture(snapshot(3000, perfectRows(), [speaker(1, 'B'), speaker(2, 'A'), speaker(3)]))
      )
    );
    writeFileSync(files.manifest, JSON.stringify(manifest));
    writeFileSync(files.limits, JSON.stringify({ 'terminal.known.wrongNameMs': 0 }));
    const run = spawnSync(
      process.execPath,
      [
        fileURLToPath(new URL('./score-speaker-reliability.mjs', import.meta.url)),
        '--capture',
        files.capture,
        '--manifest',
        files.manifest,
        '--limits',
        files.limits,
        '--out',
        files.out,
      ],
      { encoding: 'utf8' }
    );
    assert.equal(run.status, 1);
    assert.equal(run.stdout, '');
    assert.equal(run.stderr, '');
    assert.equal(JSON.parse(readFileSync(files.out, 'utf8')).limits[0].passed, false);
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
});

test('wrong profile behind the right visible name is an identity error, not a visible name error', () => {
  const rows = [row(0, 0, 1000, 1)];
  const roster = [speaker(1, 'B', 'voice_library', 'Synthetic A')];
  const result = score(
    capture(snapshot(3000, rows, roster), [snapshot(0), snapshot(500, rows, roster)])
  );
  assert.equal(result.terminal.known.wrongIdentityMs, 1000);
  assert.equal(result.terminal.known.wrongNameMs, 0);
  assert.equal(result.terminal.known.wrongProfileMs, 1000);
  assert.equal(result.live.perTurn[0].firstCorrectNameDelayMs, 500);
  assert.equal(result.live.perTurn[0].firstCorrectIdentityDelayMs, null);
  assert.equal(result.live.perTurn[0].wrongVisibleMs, 0);
  assert.equal(result.live.perTurn[0].correctNameVisibleMs, 2500);
});

test('same fixture ID cannot hide a regenerated manifest or different PCM', () => {
  const data = capture(snapshot(3000, perfectRows(), perfectRoster()));
  const changed = { ...manifest, samples: 3000 };
  assert.throws(
    () =>
      scoreSpeakerReliability({
        capture: data,
        manifest: changed,
        manifestBytes: JSON.stringify(changed),
      }),
    /generations differ/
  );
  for (const [field, value] of [
    ['input_samples', 2400],
    ['sample_rate', 16000],
    ['clean_pcm_sha256', 'c'.repeat(64)],
    ['adverse_pcm_sha256', 'c'.repeat(64)],
  ]) {
    assert.throws(
      () =>
        scoreSpeakerReliability({
          capture: { ...data, [field]: value },
          manifest,
          manifestBytes: JSON.stringify(manifest),
        }),
      /PCM provenance/
    );
  }
});

test('arbitrary supplied truth cannot bypass a correctly bound manifest', () => {
  const data = capture(snapshot(3000, perfectRows(), perfectRoster()));
  assert.throws(
    () =>
      scoreSpeakerReliability({
        capture: data,
        manifest,
        manifestBytes: JSON.stringify(manifest),
        truth: [{ speaker: 'A', start: 0, end: 2.5 }],
      }),
    /truth differs/
  );
});

test('legacy adverse truth binds to the attested transform without inventing a captured hash', () => {
  const fixture = {
    ...manifest,
    sampleRate: 16000,
    samples: 40000,
    transformVersion: 'noise-narrowband-echo-v1',
    turns: manifest.turns.map((turn) => ({
      ...turn,
      startSample: turn.startSample * 16,
      endSample: turn.endSample * 16,
    })),
  };
  const bytes = JSON.stringify(fixture);
  const data = {
    ...capture(snapshot(3000, perfectRows(), perfectRoster())),
    variant: 'adverse',
    sample_rate: 16000,
    input_samples: 40000,
    manifest_sha256: createHash('sha256').update(bytes).digest('hex'),
  };
  const truth = fixture.turns.map((turn) => ({
    speaker: turn.speaker,
    start: turn.startSample / 16000,
    end: Math.min(fixture.samples, turn.endSample + 1280) / 16000,
  }));
  const result = scoreSpeakerReliability({
    capture: data,
    manifest: fixture,
    manifestBytes: bytes,
    truth,
  });
  assert.equal(result.provenance.truthDerivationChecked, true);
  assert.equal(result.provenance.legacyTruthBinding, true);
  assert.equal(result.provenance.truthHashChecked, false);
  const truthBytes = JSON.stringify(truth);
  data.truth_sha256 = createHash('sha256').update(truthBytes).digest('hex');
  const bound = scoreSpeakerReliability({
    capture: data,
    manifest: fixture,
    manifestBytes: bytes,
    truth,
    truthBytes,
  });
  assert.equal(bound.provenance.truthHashChecked, true);
  assert.throws(
    () =>
      scoreSpeakerReliability({
        capture: data,
        manifest: fixture,
        manifestBytes: bytes,
        truth,
        truthBytes: `${truthBytes} `,
      }),
    /truth hash differs/
  );
});

test('failed or incomplete capture cannot pass limits despite apparently correct rows', () => {
  for (const fault of [
    { acoustic_settled: false },
    { embedder_loaded: false },
    { worker_started: false },
    { dropped_audio_ms: 1 },
    { sent_audio_ms: 0 },
    { uplink_wire_audio_ms: 0 },
  ]) {
    const data = { ...capture(snapshot(3000, perfectRows(), perfectRoster())), ...fault };
    const result = score(data);
    assert.equal(result.terminal.known.correctMs, 2000);
    assert.equal(result.captureValidity.valid, false);
    assert.equal(checkLimits(result, { 'terminal.known.wrongNameMs': 0 })[0].passed, false);
  }
});

test('future row evidence observed before turn onset never earns zero name latency', () => {
  const rows = [row(0, 1000, 2000, 2)];
  const roster = [speaker(2, 'B')];
  const result = score(
    capture(snapshot(2000, rows, roster), [
      snapshot(0),
      snapshot(500, rows, roster),
      snapshot(1500, rows, roster),
    ])
  );
  const turn = result.live.perTurn[1];
  assert.equal(turn.preOnsetRowEvidence, true);
  assert.equal(turn.firstCorrectNameDelayMs, 500);
  assert.equal(turn.firstCorrectIdentityDelayMs, 500);
  assert.equal(turn.settledCorrectDelayMs, 500);
});
