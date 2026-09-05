#!/usr/bin/env node
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';
import { optimalClusterMapping } from './score-native-speaker-attribution.mjs';

function requireValue(condition, message) {
  if (!condition) throw new Error(message);
}

function union(intervals) {
  const merged = [];
  for (const interval of [...intervals].sort((a, b) => a.start - b.start || a.end - b.end)) {
    const last = merged.at(-1);
    if (last && interval.start <= last.end) last.end = Math.max(last.end, interval.end);
    else merged.push({ start: interval.start, end: interval.end });
  }
  return merged;
}

const duration = (intervals) => intervals.reduce((sum, span) => sum + span.end - span.start, 0);
const overlap = (a, b) => Math.max(0, Math.min(a.end, b.end) - Math.max(a.start, b.start));
const sum = (values) => values.reduce((a, b) => a + b, 0);

function validateProvenance(capture, manifest, manifestBytes, suppliedTruth, truthBytes) {
  requireValue(
    typeof manifestBytes === 'string' || Buffer.isBuffer(manifestBytes),
    'exact manifest bytes are required'
  );
  const digest = createHash('sha256').update(manifestBytes).digest('hex');
  requireValue(
    capture.manifest_sha256 === digest &&
      JSON.stringify(JSON.parse(manifestBytes.toString())) === JSON.stringify(manifest),
    'capture and supplied manifest generations differ'
  );
  requireValue(
    capture.fixture_id === manifest.id &&
      Number.isInteger(manifest.samples) &&
      manifest.samples > 0 &&
      Number.isInteger(manifest.sampleRate) &&
      manifest.sampleRate > 0 &&
      capture.input_samples === manifest.samples &&
      capture.sample_rate === manifest.sampleRate &&
      /^[a-f0-9]{64}$/.test(manifest.cleanPcmSha256) &&
      /^[a-f0-9]{64}$/.test(manifest.adversePcmSha256) &&
      capture.clean_pcm_sha256 === manifest.cleanPcmSha256 &&
      capture.adverse_pcm_sha256 === manifest.adversePcmSha256,
    'capture PCM provenance differs from manifest'
  );
  requireValue(['clean', 'adverse'].includes(capture.variant), 'capture variant is invalid');
  if (capture.variant === 'adverse')
    requireValue(
      manifest.transformVersion === 'noise-narrowband-echo-v1' && manifest.sampleRate === 16000,
      'adverse truth transform is not supported'
    );
  const expected = manifest.turns.map((turn) => ({
    speaker: turn.speaker,
    start: turn.startSample / manifest.sampleRate,
    end:
      Math.min(manifest.samples, turn.endSample + (capture.variant === 'adverse' ? 1280 : 0)) /
      manifest.sampleRate,
  }));
  if (suppliedTruth)
    requireValue(
      suppliedTruth.length === expected.length &&
        suppliedTruth.every(
          (turn, i) =>
            turn.speaker === expected[i].speaker &&
            turn.start === expected[i].start &&
            turn.end === expected[i].end
        ),
      'supplied truth differs from the manifest derivation'
    );
  if (truthBytes !== undefined)
    requireValue(
      suppliedTruth &&
        JSON.stringify(JSON.parse(truthBytes.toString())) === JSON.stringify(suppliedTruth),
      'supplied truth bytes differ from parsed truth'
    );
  let truthHashChecked = false;
  if (capture.truth_sha256 && truthBytes !== undefined) {
    requireValue(
      createHash('sha256').update(truthBytes).digest('hex') === capture.truth_sha256,
      'captured truth hash differs from supplied truth'
    );
    truthHashChecked = true;
  }
  return {
    manifestHashChecked: true,
    pcmMetadataChecked: true,
    truthDerivationChecked: true,
    truthHashChecked,
    legacyTruthBinding: !capture.truth_sha256,
    variant: capture.variant,
  };
}

function captureValidity(capture, terminal) {
  const reasons = [];
  for (const key of ['worker_started', 'embedder_loaded', 'acoustic_settled']) {
    if (capture[key] !== true) reasons.push(key);
  }
  const inputDurationMs = Math.floor((capture.input_samples * 1000) / capture.sample_rate);
  // The producer's drain assertion allows the final incomplete audio tick.
  const drainToleranceMs = 100;
  if (
    !Number.isFinite(capture.sent_audio_ms) ||
    capture.sent_audio_ms < inputDurationMs - drainToleranceMs
  )
    reasons.push('incomplete_audio_drain');
  if (capture.dropped_audio_ms !== 0) reasons.push('dropped_audio');
  if (
    capture.uplink_wire_audio_ms != null &&
    (!Number.isFinite(capture.uplink_wire_audio_ms) ||
      capture.uplink_wire_audio_ms < inputDurationMs - drainToleranceMs)
  )
    reasons.push('incomplete_wire_delivery');
  if (terminal.rows.count === 0) reasons.push('no_transcript_rows');
  return {
    valid: reasons.length === 0,
    reasons,
    inputDurationMs,
    drainToleranceMs,
    wireDeliveryMeasured: capture.uplink_wire_audio_ms != null,
  };
}

function fixtureTruth(manifest, suppliedTruth) {
  requireValue(Array.isArray(manifest?.enrollment), 'manifest enrollment is required');
  const known = new Set(manifest.enrollment.map((entry) => entry.speaker));
  const input =
    suppliedTruth ??
    manifest.turns?.map((turn) => ({
      speaker: turn.speaker,
      start: turn.startSample / manifest.sampleRate,
      end: turn.endSample / manifest.sampleRate,
    }));
  requireValue(Array.isArray(input) && input.length > 0, 'truth intervals are required');
  const turns = input.map((turn, index) => {
    requireValue(/^[A-Z]$/.test(turn.speaker), 'truth requires synthetic single-letter aliases');
    const start = turn.start * 1000;
    const end = turn.end * 1000;
    requireValue(
      Number.isFinite(start) && Number.isFinite(end) && start >= 0 && end > start,
      'truth interval bounds are invalid'
    );
    return { speaker: turn.speaker, start, end, index };
  });
  const speakers = [...new Set(turns.map((turn) => turn.speaker))].sort();
  requireValue(speakers.length <= 12, 'one-to-one mapping supports at most twelve truth speakers');
  requireValue(
    [...known].every((speaker) => speakers.includes(speaker)),
    'enrollment alias is absent from truth'
  );
  const bySpeaker = new Map(
    speakers.map((speaker) => [speaker, union(turns.filter((turn) => turn.speaker === speaker))])
  );
  return { known, turns, speakers, bySpeaker };
}

function normalizeProjection(capturedRows, publicSpeakers, profileTruth, profileDisplayNames) {
  requireValue(
    Array.isArray(capturedRows) && Array.isArray(publicSpeakers),
    'snapshot public rows and roster are required'
  );
  const roster = new Map(
    publicSpeakers.map((speaker) => {
      requireValue(
        Number.isInteger(speaker.speaker) &&
          typeof speaker.match_source === 'string' &&
          (speaker.display_name === null || typeof speaker.display_name === 'string'),
        'public speaker state is invalid'
      );
      return [speaker.speaker, speaker];
    })
  );
  const rows = capturedRows
    .map((row) => {
      requireValue(
        Number.isFinite(row.start_ms) &&
          Number.isFinite(row.end_ms) &&
          row.start_ms >= 0 &&
          row.end_ms >= row.start_ms,
        'captured row bounds are invalid'
      );
      requireValue(
        row.speaker === null || Number.isInteger(row.speaker),
        'captured cluster state is invalid'
      );
      const publicSpeaker = roster.get(row.speaker);
      const visibleCluster =
        !!publicSpeaker && publicSpeaker.match_source.toLowerCase() !== 'provisional';
      const named = visibleCluster && !!publicSpeaker.display_name?.trim();
      const profileAlias =
        publicSpeaker?.profile_id == null ? null : (profileTruth[publicSpeaker.profile_id] ?? null);
      const hasProfile = publicSpeaker?.profile_id != null;
      const displayAlias = publicSpeaker?.display_name?.trim();
      const nameProfile = Object.keys(profileDisplayNames).find(
        (profile) => profileDisplayNames[profile] === displayAlias
      );
      const nameAlias = named && nameProfile ? (profileTruth[nameProfile] ?? null) : null;
      return {
        start: row.start_ms,
        end: row.end_ms,
        cluster: row.speaker === null ? null : String(row.speaker),
        visibleCluster,
        provisional: publicSpeaker?.match_source.toLowerCase() === 'provisional',
        named,
        nameKey: named ? displayAlias : null,
        nameAlias,
        profileAlias,
        hasProfile,
      };
    })
    .filter((row) => row.end > row.start);
  const unique = new Map(rows.map((row) => [JSON.stringify(row), row]));
  return {
    rows: [...unique.values()],
    duplicateRows: rows.length - unique.size,
    namedSpeakerCount: [...roster.values()].filter(
      (speaker) =>
        speaker.match_source.toLowerCase() !== 'provisional' && speaker.display_name?.trim()
    ).length,
    profileSpeakerCount: [...roster.values()].filter((speaker) => speaker.profile_id != null)
      .length,
  };
}

// Capture normalization is kept separate from scoring: an unconfirmed engine
// name must never enter the fixed-identity evaluation as a public identity.
function normalizeCapture(capture) {
  requireValue(
    capture?.schema_version === 1 && capture.lane === 'headless_native_core',
    'unsupported capture schema or lane'
  );
  requireValue(
    Array.isArray(capture.snapshots) && capture.snapshots.length > 0,
    'capture snapshots are required'
  );
  requireValue(
    Number.isFinite(capture.audio_origin_elapsed_ms) && capture.audio_origin_elapsed_ms >= 0,
    'capture audio origin is required'
  );
  requireValue(
    capture.profile_truth && typeof capture.profile_truth === 'object',
    'fixed profile truth is required'
  );
  requireValue(
    capture.profile_display_names && typeof capture.profile_display_names === 'object',
    'fixed profile display names are required'
  );
  requireValue(capture.final_snapshot, 'capture final snapshot is required');
  let previous = -1;
  const snapshots = [];
  for (const snapshot of [...capture.snapshots, capture.final_snapshot]) {
    requireValue(
      Number.isFinite(snapshot.elapsed_ms) &&
        snapshot.elapsed_ms >= 0 &&
        snapshot.elapsed_ms >= previous,
      'snapshot elapsed times must not decrease'
    );
    previous = snapshot.elapsed_ms;
    const normalized = {
      ...normalizeProjection(
        snapshot.rows,
        snapshot.ui_speakers,
        capture.profile_truth,
        capture.profile_display_names
      ),
      elapsed: snapshot.elapsed_ms,
    };
    if (snapshots.at(-1)?.elapsed === normalized.elapsed) snapshots.pop();
    snapshots.push(normalized);
  }
  return {
    snapshots,
    origin: capture.audio_origin_elapsed_ms,
    end: capture.final_snapshot.elapsed_ms,
  };
}

function classifyIdentity(rows, speaker, known) {
  if (rows.length === 0) return 'missing';
  const named = rows.filter((row) => row.named);
  if (!known)
    return named.length > 0 || rows.some((row) => row.hasProfile) ? 'falseAccepted' : 'rejected';
  if (named.some((row) => row.nameAlias !== speaker)) return 'wrongName';
  if (named.some((row) => row.profileAlias !== speaker)) return 'wrongIdentity';
  if (named.length > 0) return 'correct';
  return 'unnamed';
}

function cellsForTruth(rows, truth) {
  const cells = [];
  for (const [speaker, intervals] of truth.bySpeaker) {
    for (const interval of intervals) {
      const boundaries = [
        ...new Set([
          interval.start,
          interval.end,
          ...rows
            .flatMap((row) => [row.start, row.end])
            .filter((t) => t > interval.start && t < interval.end),
        ]),
      ].sort((a, b) => a - b);
      for (let i = 1; i < boundaries.length; i++) {
        const start = boundaries[i - 1];
        const end = boundaries[i];
        cells.push({
          speaker,
          start,
          end,
          rows: rows.filter((row) => overlap(row, { start, end }) > 0),
        });
      }
    }
  }
  return cells;
}

function scoreSnapshot(snapshot, truth, libraryMode) {
  const rows = snapshot.rows;
  const rawClusters = new Set(rows.map((row) => row.cluster).filter(Boolean));
  const visible = new Set(
    rows.filter((row) => row.visibleCluster && row.cluster).map((row) => row.cluster)
  );
  const weights = new Map();
  for (const cluster of visible) {
    const spans = union(rows.filter((row) => row.visibleCluster && row.cluster === cluster));
    weights.set(
      cluster,
      new Map(
        truth.speakers.map((speaker) => [
          speaker,
          sum(
            spans.flatMap((span) =>
              truth.bySpeaker.get(speaker).map((target) => overlap(span, target))
            )
          ),
        ])
      )
    );
  }
  const mapping = optimalClusterMapping(visible, truth.speakers, weights);
  const result = {
    sourceUtteranceMs: sum([...truth.bySpeaker.values()].map(duration)),
    transcriptCoveredMs: 0,
    missingMs: 0,
    duplicateRows: snapshot.duplicateRows,
    known: {
      correctMs: 0,
      wrongNameMs: 0,
      wrongIdentityMs: 0,
      unnamedMs: 0,
      missingMs: 0,
      correctProfileMs: 0,
      wrongProfileMs: 0,
      noProfileMs: 0,
    },
    unseen: { rejectedMs: 0, falseAcceptedMs: 0, missingMs: 0 },
    anonymous: {
      correctMs: 0,
      confusedMs: 0,
      noClusterMs: 0,
      provisionalMs: 0,
      unprojectedMs: 0,
      rawClusterCount: rawClusters.size,
      visibleClusterCount: visible.size,
      mappedClusterCount: mapping.size,
      extraVisibleClusterCount: visible.size - mapping.size,
      missingMappedSpeakerCount: truth.speakers.length - mapping.size,
    },
    rows: { count: rows.length, mixedSpeakerCount: 0, summedRowMinoritySourceMs: 0 },
    perSpeaker: [],
  };
  if (libraryMode === 'none')
    result.noLibrary = {
      unnamedUnlinkedMs: 0,
      falseNamedMs: 0,
      profileAssignedMs: 0,
      invalidIdentityMs: 0,
      missingMs: 0,
      unexpectedNamedSpeakerCount: snapshot.namedSpeakerCount,
      unexpectedProfileSpeakerCount: snapshot.profileSpeakerCount,
    };
  for (const cell of cellsForTruth(rows, truth)) {
    const ms = cell.end - cell.start;
    if (cell.rows.length > 0) result.transcriptCoveredMs += ms;
    else result.missingMs += ms;
    const known = truth.known.has(cell.speaker);
    const bucket = known ? result.known : result.unseen;
    bucket[`${classifyIdentity(cell.rows, cell.speaker, known)}Ms`] += ms;
    if (result.noLibrary) {
      const named = cell.rows.some((row) => row.named);
      const linked = cell.rows.some((row) => row.hasProfile);
      if (named) result.noLibrary.falseNamedMs += ms;
      if (linked) result.noLibrary.profileAssignedMs += ms;
      const category =
        cell.rows.length === 0
          ? 'missingMs'
          : named || linked
            ? 'invalidIdentityMs'
            : 'unnamedUnlinkedMs';
      result.noLibrary[category] += ms;
    }
    if (known && cell.rows.length > 0) {
      const profiles = cell.rows.filter((row) => row.hasProfile);
      const profileBucket =
        profiles.length === 0
          ? 'noProfileMs'
          : profiles.some((row) => row.profileAlias !== cell.speaker)
            ? 'wrongProfileMs'
            : 'correctProfileMs';
      result.known[profileBucket] += ms;
    }
    if (cell.rows.length === 0) continue;
    const clusters = cell.rows
      .filter((row) => row.visibleCluster && row.cluster)
      .map((row) => row.cluster);
    if (clusters.length === 0) {
      const unnamedKind = !cell.rows.some((row) => row.cluster)
        ? 'noClusterMs'
        : cell.rows.some((row) => row.provisional)
          ? 'provisionalMs'
          : 'unprojectedMs';
      result.anonymous[unnamedKind] += ms;
    } else if (clusters.some((cluster) => mapping.get(cluster) !== cell.speaker)) {
      result.anonymous.confusedMs += ms;
    } else result.anonymous.correctMs += ms;
  }
  for (const row of rows) {
    const amounts = truth.speakers.map((speaker) =>
      sum(truth.bySpeaker.get(speaker).map((span) => overlap(span, row)))
    );
    if (amounts.filter((ms) => ms > 0).length > 1) {
      result.rows.mixedSpeakerCount++;
      result.rows.summedRowMinoritySourceMs += sum(amounts) - Math.max(...amounts);
    }
  }
  result.perSpeaker = truth.speakers.map((speaker) => {
    const touched = [...weights.values()].filter((weight) => weight.get(speaker) > 0).length;
    return {
      speaker,
      sourceUtteranceMs: duration(truth.bySpeaker.get(speaker)),
      visibleClustersTouching: touched,
      fragmentsBeyondOne: Math.max(0, touched - 1),
      hasMappedCluster: [...mapping.values()].includes(speaker),
    };
  });
  if (libraryMode === 'none') {
    result.known = undefined;
    result.unseen = undefined;
  }
  return result;
}

function liveTurn(turn, capture, known) {
  const onset = capture.origin + turn.start;
  const stateAt = (snapshot, elapsed = snapshot.elapsed) => {
    const rows = snapshot.rows.filter((row) => overlap(row, turn) > 0);
    return {
      elapsed,
      state: classifyIdentity(rows, turn.speaker, known),
      visibleState:
        rows.length === 0
          ? 'missing'
          : !rows.some((row) => row.named)
            ? 'unnamed'
            : known &&
                rows.filter((row) => row.named).every((row) => row.nameAlias === turn.speaker)
              ? 'correct'
              : 'wrongName',
      signature: JSON.stringify(
        [
          ...new Set(
            rows.map((row) =>
              row.named ? JSON.stringify([row.nameKey, row.profileAlias]) : 'unnamed'
            )
          ),
        ].sort()
      ),
    };
  };
  const prior = capture.snapshots.findLast((snapshot) => snapshot.elapsed < onset);
  const history = capture.snapshots
    .filter((snapshot) => snapshot.elapsed >= onset)
    .map((snapshot) => stateAt(snapshot));
  const initial = prior
    ? stateAt(prior, onset)
    : { elapsed: onset, state: 'missing', visibleState: 'missing', signature: '[]' };
  const states = [initial, ...history];
  const correctState = known ? 'correct' : 'rejected';
  const first = history.find(
    (entry) => entry.elapsed <= capture.end && entry.state === correctState
  );
  const firstName = history.find(
    (entry) => entry.elapsed <= capture.end && entry.visibleState === 'correct'
  );
  let settled = null;
  for (
    let i = history.length - 1;
    i >= 0 && history[i].elapsed <= capture.end && history[i].state === correctState;
    i--
  )
    settled = history[i];
  const dwell = { correctNameVisibleMs: 0, wrongVisibleMs: 0, unnamedVisibleMs: 0, absentMs: 0 };
  for (let i = 0; i < states.length; i++) {
    const ms = Math.max(0, (states[i + 1]?.elapsed ?? capture.end) - states[i].elapsed);
    const state = states[i].visibleState;
    const key =
      state === 'missing'
        ? 'absentMs'
        : state === 'unnamed'
          ? 'unnamedVisibleMs'
          : ['wrongName', 'falseAccepted'].includes(state)
            ? 'wrongVisibleMs'
            : 'correctNameVisibleMs';
    dwell[key] += ms;
  }
  return {
    turn: turn.index,
    speaker: turn.speaker,
    enrolled: known,
    firstCorrectNameDelayMs: known && firstName ? Math.max(0, firstName.elapsed - onset) : null,
    firstCorrectIdentityDelayMs: known && first ? Math.max(0, first.elapsed - onset) : null,
    firstCorrectRejectionDelayMs: !known && first ? Math.max(0, first.elapsed - onset) : null,
    settledCorrectDelayMs: settled ? Math.max(0, settled.elapsed - onset) : null,
    observedAfterOnset: history.length > 0,
    preOnsetRowEvidence: !!prior?.rows.some((row) => overlap(row, turn) > 0),
    stateTransitions: history.filter((entry, i) => i > 0 && entry.state !== history[i - 1].state)
      .length,
    identityTransitions: history.filter(
      (entry, i) => i > 0 && entry.signature !== history[i - 1].signature
    ).length,
    ...dwell,
  };
}

export function scoreSpeakerReliability({
  capture,
  manifest,
  manifestBytes,
  truth: suppliedTruth,
  truthBytes,
}) {
  const libraryMode = capture.library_mode === undefined ? 'heldout' : capture.library_mode;
  requireValue(['heldout', 'none'].includes(libraryMode), 'unsupported library mode');
  if (libraryMode === 'none')
    requireValue(
      Array.isArray(capture.enrollment) &&
        capture.enrollment.length === 0 &&
        [capture.profile_truth, capture.profile_display_names].every(
          (map) =>
            map !== null &&
            typeof map === 'object' &&
            !Array.isArray(map) &&
            Object.keys(map).length === 0
        ),
      'no-library captures require empty enrollment and profile maps'
    );
  const provenance = validateProvenance(
    capture,
    manifest,
    manifestBytes,
    suppliedTruth,
    truthBytes
  );
  requireValue(
    !capture?.fixture_id || capture.fixture_id === manifest?.id,
    'capture and manifest fixture IDs differ'
  );
  requireValue(
    capture?.variant !== 'adverse' || Array.isArray(suppliedTruth),
    'adverse capture requires explicit adverse truth'
  );
  const truth = fixtureTruth(manifest, suppliedTruth);
  if (libraryMode === 'none') truth.known.clear();
  requireValue(
    [...truth.known].every(
      (alias) =>
        capture?.profile_truth?.[alias] === alias &&
        typeof capture?.profile_display_names?.[alias] === 'string'
    ),
    'capture profile truth differs from fixture enrollment'
  );
  requireValue(
    capture.public_projection === undefined ||
      ['unlimited_buffer_roster', 'configured_limit_buffer_roster'].includes(
        capture.public_projection
      ),
    'unsupported public projection scope'
  );
  const normalized = normalizeCapture(capture);
  const perTurn = truth.turns.map((turn) =>
    liveTurn(turn, normalized, truth.known.has(turn.speaker))
  );
  const terminal = scoreSnapshot(normalized.snapshots.at(-1), truth, libraryMode);
  const result = {
    schemaVersion: 1,
    libraryMode,
    provenance,
    captureValidity: captureValidity(capture, terminal),
    publicProjection: capture.public_projection ?? 'unlimited_buffer_roster',
    lane: 'headless_native_core_public_projection',
    method: 'source_utterance_interval_coverage',
    formalDer: false,
    limitations: [
      'This scores public speaker projection on captured scalar rows, not actual React grouping or native rendering.',
      'Truth marks source utterances including internal pauses; these are not frame-level speech DER scores.',
      'Snapshot dwell integrates piecewise-constant observed states; name delays are snapshot-resolution estimates, since sequential projection reads are not atomic.',
      'A first correct name means a correctly named row overlaps the turn; it does not establish full-turn coverage. Fixed-identity delay and settle additionally require the right profile.',
      'A scalar row is evaluated against every overlapping truth speaker; mixed or duplicate competing owners cannot hide minority contamination.',
      'summedRowMinoritySourceMs sums minority overlap per distinct scalar row; coverage totals separately union overlapping rows.',
    ],
    truthSpeakerCount: truth.speakers.length,
    enrolledSpeakerCount: truth.known.size,
    terminal,
    live: {
      snapshotCount: normalized.snapshots.length,
      maxSnapshotGapMs: Math.max(
        0,
        ...normalized.snapshots
          .slice(1)
          .map((snapshot, i) => snapshot.elapsed - normalized.snapshots[i].elapsed)
      ),
      knownTurnsUnresolved: perTurn.filter(
        (turn) => turn.enrolled && turn.firstCorrectNameDelayMs === null
      ).length,
      knownTurnsIdentityUnresolved: perTurn.filter(
        (turn) => turn.enrolled && turn.firstCorrectIdentityDelayMs === null
      ).length,
      knownTurnsNotSettled: perTurn.filter(
        (turn) => turn.enrolled && turn.settledCorrectDelayMs === null
      ).length,
      unseenTurnsUnresolved: perTurn.filter(
        (turn) => !turn.enrolled && turn.firstCorrectRejectionDelayMs === null
      ).length,
      perTurn,
      perVoice: truth.speakers.map((speaker) => {
        const turns = perTurn.filter((turn) => turn.speaker === speaker);
        const onset = Math.min(
          ...truth.turns.filter((turn) => turn.speaker === speaker).map((turn) => turn.start)
        );
        const delays = turns.flatMap((turn) => {
          const delay = turn.firstCorrectNameDelayMs;
          return delay === null ? [] : [truth.turns[turn.turn].start + delay - onset];
        });
        return {
          speaker,
          enrolled: truth.known.has(speaker),
          firstCorrectNameDelayMs: delays.length ? Math.min(...delays) : null,
        };
      }),
    },
  };
  if (libraryMode === 'none') {
    result.limitations[3] =
      'With no library, unnamed/unlinked row delay measures absence of an unexpected identity, not correct anonymous speaker separation; evaluate anonymous mapping and coverage separately.';
    result.live = {
      snapshotCount: result.live.snapshotCount,
      maxSnapshotGapMs: result.live.maxSnapshotGapMs,
      unnamedUnlinkedTurnsUnresolved: result.live.unseenTurnsUnresolved,
      perTurn: perTurn.map((turn) => ({
        turn: turn.turn,
        speaker: turn.speaker,
        firstUnnamedUnlinkedRowDelayMs: turn.firstCorrectRejectionDelayMs,
        settledUnnamedUnlinkedRowDelayMs: turn.settledCorrectDelayMs,
        observedAfterOnset: turn.observedAfterOnset,
        preOnsetRowEvidence: turn.preOnsetRowEvidence,
        stateTransitions: turn.stateTransitions,
        identityTransitions: turn.identityTransitions,
        falseNamedVisibleMs: turn.wrongVisibleMs,
        unnamedVisibleMs: turn.unnamedVisibleMs,
        absentMs: turn.absentMs,
      })),
    };
  }
  return result;
}

export function scoreSavedSpeakerReliability({
  saved,
  sourceCapture,
  sourceCaptureBytes,
  manifest,
  manifestBytes,
  truth: suppliedTruth,
  truthBytes,
}) {
  const hash = (bytes) => createHash('sha256').update(bytes).digest('hex');
  requireValue(
    typeof sourceCaptureBytes === 'string' || Buffer.isBuffer(sourceCaptureBytes),
    'exact source capture bytes required'
  );
  requireValue(
    saved?.schema_version === 1 &&
      saved.lane === 'offline_saved_acoustic_attribution' &&
      saved.source_capture_sha256 === hash(sourceCaptureBytes) &&
      JSON.stringify(JSON.parse(sourceCaptureBytes.toString())) === JSON.stringify(sourceCapture),
    'saved result source binding differs'
  );
  const sourceScore = scoreSpeakerReliability({
    capture: sourceCapture,
    manifest,
    manifestBytes,
    truth: suppliedTruth,
    truthBytes,
  });
  requireValue(sourceScore.captureValidity.valid, 'unhealthy source capture');
  requireValue(sourceScore.provenance.truthHashChecked, 'saved scoring requires exact truth bytes');
  requireValue(
    sourceCapture.vendor !== 'soniox' || sourceScore.captureValidity.wireDeliveryMeasured,
    'source wire delivery was not measured'
  );
  for (const key of ['fixture_id', 'variant', 'manifest_sha256', 'truth_sha256'])
    requireValue(saved[key] === sourceCapture[key], 'saved fixture generation differs');
  requireValue(
    saved.source_vendor === sourceCapture.vendor &&
      saved.source_library_mode === sourceCapture.library_mode,
    'source condition differs'
  );
  requireValue(['heldout', 'none'].includes(saved.library_mode), 'invalid saved library condition');
  for (const key of ['embedding_model_sha256', 'segmentation_model_sha256'])
    requireValue(/^[a-f0-9]{64}$/.test(saved[key]), 'saved model identity required');
  const enrolled = saved.library_mode === 'heldout' ? manifest.enrollment : [];
  const expectedEnrollment = enrolled.map((clip) => ({
    profile_id: clip.speaker,
    pcm_sha256: clip.pcmSha256,
    source_start: clip.sourceStart,
    source_end: clip.sourceEnd,
    used_start: 0,
    used_end: Math.floor((clip.sourceEnd - clip.sourceStart) / 2),
  }));
  requireValue(
    isDeepStrictEqual(saved.enrollment, expectedEnrollment) &&
      JSON.stringify(saved.profiles) === JSON.stringify(enrolled.map((clip) => clip.speaker)),
    'saved enrollment differs from replay condition'
  );
  const original = sourceCapture.final_snapshot.rows;
  requireValue(
    Array.isArray(saved.rows) && saved.rows.length === original.length && saved.rows.length <= 1000,
    'saved rows must preserve source count'
  );
  const ids = new Set();
  const roster = new Map();
  for (const [index, row] of saved.rows.entries()) {
    requireValue(
      Number.isSafeInteger(row.row) && row.row >= 0 && !ids.has(row.row),
      'saved row identity invalid'
    );
    ids.add(row.row);
    for (const key of ['row', 'start_ms', 'end_ms'])
      requireValue(
        Number.isSafeInteger(row[key]) && row[key] === original[index][key],
        'saved source row changed'
      );
    requireValue(
      (row.cluster === null || (Number.isSafeInteger(row.cluster) && row.cluster >= 0)) &&
        (row.profile_id === null ||
          (typeof row.profile_id === 'string' &&
            row.profile_id.length > 0 &&
            row.profile_id.length <= 64 &&
            row.cluster !== null)),
      'saved decision invalid'
    );
    if (row.cluster !== null) {
      const speaker = {
        speaker: row.cluster,
        profile_id: row.profile_id,
        display_name: row.profile_id === null ? null : `Synthetic ${row.profile_id}`,
        match_source: 'acoustic',
      };
      requireValue(
        !roster.has(row.cluster) || roster.get(row.cluster).profile_id === row.profile_id,
        'saved cluster has conflicting profile decisions'
      );
      roster.set(row.cluster, speaker);
    }
  }
  const profileTruth = Object.fromEntries(enrolled.map((clip) => [clip.speaker, clip.speaker]));
  const profileNames = Object.fromEntries(
    enrolled.map((clip) => [clip.speaker, `Synthetic ${clip.speaker}`])
  );
  const projection = normalizeProjection(
    saved.rows.map((row) => ({ ...row, speaker: row.cluster })),
    [...roster.values()],
    profileTruth,
    profileNames
  );
  const truth = fixtureTruth(manifest, suppliedTruth);
  if (saved.library_mode === 'none') truth.known.clear();
  return {
    schemaVersion: 1,
    lane: 'offline_saved_acoustic_attribution',
    libraryMode: saved.library_mode,
    formalDer: false,
    method: 'source_utterance_interval_coverage',
    sourceCaptureSha256: saved.source_capture_sha256,
    sourceVendor: saved.source_vendor,
    sourceLibraryMode: saved.source_library_mode,
    provenance: sourceScore.provenance,
    embeddingModelSha256: saved.embedding_model_sha256,
    segmentationModelSha256: saved.segmentation_model_sha256,
    captureValidity: { valid: true, reasons: [], scope: 'frozen_source_and_saved_row_contract' },
    sourceCaptureValidity: sourceScore.captureValidity,
    terminal: scoreSnapshot(projection, truth, saved.library_mode),
    limitations: [
      'Saved acoustic decisions on frozen caption rows; not persistence, UI, or a new vendor session.',
      'Model hashes are attested by the pinned producer; the scorer does not read local model files.',
      'Source utterances include pauses and overlap; this is not formal DER.',
      'No live latency, dwell, or correction speed is measured.',
    ],
  };
}

export function checkLimits(score, limits = {}) {
  return Object.entries(limits).map(([path, maximum]) => {
    const value = path.split('.').reduce((entry, key) => entry?.[key], score);
    requireValue(
      typeof value === 'number' &&
        Number.isFinite(value) &&
        typeof maximum === 'number' &&
        Number.isFinite(maximum),
      'limits require finite numeric score fields and maxima'
    );
    return {
      metric: path,
      maximum,
      actual: value,
      passed: score.captureValidity.valid && value <= maximum,
    };
  });
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  try {
    const args = {};
    for (let i = 2; i < process.argv.length; i += 2) {
      const flag = process.argv[i];
      requireValue(
        ['--capture', '--manifest', '--truth', '--limits', '--out', '--saved'].includes(flag) &&
          process.argv[i + 1],
        'usage: score-speaker-reliability.mjs --capture file --manifest file [--truth file] [--saved file (requires --truth)] [--limits file] [--out file]'
      );
      args[flag.slice(2)] = process.argv[i + 1];
    }
    requireValue(args.capture && args.manifest, 'capture and manifest arguments are required');
    const read = (file) => JSON.parse(readFileSync(file, 'utf8'));
    const manifestBytes = readFileSync(args.manifest);
    const truthBytes = args.truth ? readFileSync(args.truth) : undefined;
    const input = {
      capture: read(args.capture),
      manifest: JSON.parse(manifestBytes.toString()),
      manifestBytes,
      truth: truthBytes ? JSON.parse(truthBytes.toString()) : undefined,
      truthBytes,
    };
    const score = args.saved
      ? scoreSavedSpeakerReliability({
          ...input,
          saved: read(args.saved),
          sourceCapture: input.capture,
          sourceCaptureBytes: readFileSync(args.capture),
        })
      : scoreSpeakerReliability(input);
    if (args.limits) score.limits = checkLimits(score, read(args.limits));
    const output = `${JSON.stringify(score, null, 2)}\n`;
    if (args.out) writeFileSync(args.out, output);
    else process.stdout.write(output);
    if (!score.captureValidity.valid || score.limits?.some((limit) => !limit.passed))
      process.exitCode = 1;
  } catch {
    // Input and filesystem errors may contain local paths or transcript text.
    console.error(
      'Speaker reliability scoring failed: check capture schema, truth, and numeric limits.'
    );
    process.exitCode = 2;
  }
}
