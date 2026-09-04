import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { checkLimits, scoreSpeakerReliability } from './score-speaker-reliability.mjs';

const manifest = {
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
const score = (data, options = {}) =>
  scoreSpeakerReliability({ manifest, capture: data, ...options });

test('correct names and unseen rejection are separate from anonymous one-to-one mapping', () => {
  const result = score(capture(snapshot(3000, perfectRows(), perfectRoster())));
  assert.equal(result.terminal.known.correctMs, 2000);
  assert.equal(result.terminal.unseen.rejectedMs, 500);
  assert.equal(result.terminal.anonymous.correctMs, 2500);
  assert.equal(result.terminal.anonymous.mappedClusterCount, 3);
  assert.equal(result.terminal.missingMs, 0);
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
  assert.throws(() => score(adverse), /explicit adverse truth/);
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
