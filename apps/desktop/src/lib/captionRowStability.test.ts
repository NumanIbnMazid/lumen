import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  truncateSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import type { Speaker } from '../hooks/useSpeakers.js';
import { buildSpeakerNameMap } from '../hooks/useSpeakers.js';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import {
  CROSS_VENDOR_LIVE_ACCEPTANCE_VENDORS,
  createCrossVendorAcceptanceFixture,
  scoreCrossVendorAcceptance,
} from './crossVendorLiveAcceptance.testSupport.js';
import { EMPTY_GROUPING_CACHE, regroupIncrementally } from './incrementalGrouping.js';
import {
  type CapturedTranscriptRow,
  EVIDENCE_BARRIER_EVENT,
  EVIDENCE_BARRIER_SENTINEL,
  MAX_MEETING_EVIDENCE_MANIFEST_BYTES,
  MAX_MEETING_ROWS_BYTES,
  MEETING_FIXTURE_ID,
  MEETING_FIXTURE_PCM_SHA256,
  type MeetingEvidenceManifest,
  type SonioxBoundaryPipelineSnapshot,
  artifactEvidence,
  capturedRowToTranscriptSegment,
  evidenceCapability,
  loadMeetingEvidenceCapture,
  verifyMeetingEvidenceCaptureData,
} from './meetingEvidenceCapture.testSupport.js';
import {
  isProvisionalRowSpeaker,
  speakerCaptionName,
  stableSpeakerOrder,
} from './speakerDisplay.js';
import type { Sentence } from './transcript.js';
import { segmentsEqual } from './transcriptCursor.js';
import { coalesceTrailingProvisionalTurn } from './transcriptTailView.js';
import { backendTurnKey } from './transcriptTurns.js';

/**
 * D1-A: did a row a reader had already read lose its tail?
 *
 * No gate in this repository asked that. The two that look like they do ask
 * about row *membership* — "never moves a settled row to another line"
 * (`realVendorReflow.ts:97`, `meetingCaptionQuality.test.ts:259`) — keyed on
 * position, with the trailing row exempted by `min(prev, now) - 1`. Every
 * truncation event these captures contain lands in the previous frame's
 * trailing row, so those gates report zero migrations while words disappear off
 * the screen. That is why this file keys on `sentence.id` and exempts nothing.
 *
 * The producing chain, read in this tree: a vendor final commits with
 * `speaker_id: None` in local-first mode
 * (`src-tauri/src/live_transcript_buffer.rs:1241`); the rolling acoustic window
 * later writes a cluster id onto a batch of those already-committed rows
 * (`:1548-1560`); the grouper re-asks the boundary question with the new id
 * (`transcript.ts:208` via `transcriptTurns.ts:81`) and a *new* break opens
 * inside a row that is already on screen. `establishedBreaks` cannot prevent it
 * — it only makes breaks that already exist sticky
 * (`incrementalGrouping.ts:66-69`).
 *
 * Captures are paid vendor runs. A vendor with no capture, or with a capture
 * that holds no late attribution, does not get a quiet green here: it skips, and
 * says out loud that D1-A went unmeasured for it.
 */

const CAPTURE_DIR = resolve(
  dirname(fileURLToPath(import.meta.url)),
  '../../../../.qa-fixtures/live-sequence'
);

type CapturedRow = CapturedTranscriptRow;

function loadJson<T>(path: string): T | null {
  if (!existsSync(path)) return null;
  try {
    const parsed = JSON.parse(readFileSync(path, 'utf8')) as T;
    return Array.isArray(parsed) && parsed.length > 0 ? parsed : null;
  } catch {
    return null;
  }
}

const loadFrames = (vendor: string) =>
  loadJson<CapturedRow[][]>(resolve(CAPTURE_DIR, `${vendor}-meeting-rows.json`));

const loadSpeakers = (vendor: string) =>
  loadJson<Speaker[]>(resolve(CAPTURE_DIR, `${vendor}-meeting-speakers.json`));

const toSegment = capturedRowToTranscriptSegment;

const syntheticCapturedRow = (
  id: string,
  turn_key: string | null,
  turnKey?: string | null
): CapturedRow => ({
  id,
  meeting_id: 'synthetic-meeting',
  start_ms: id === 'row-a' ? 0 : 1_000,
  end_ms: id === 'row-a' ? 1_000 : 2_000,
  text: id === 'row-a' ? 'first' : 'second',
  language: 'en',
  speaker_id: 'speaker-a',
  speaker_updated_at: null,
  speaker_update_reason: null,
  turn_key,
  ...(turnKey === undefined ? {} : { turnKey }),
});

describe('caption stability capture turn membership', () => {
  it('keeps equal-speaker rows with distinct valid backend turn keys separate', () => {
    const rows = [
      syntheticCapturedRow('row-a', 'turn-00000000000000000000000000000001'),
      syntheticCapturedRow('row-b', 'turn-00000000000000000000000000000002'),
    ];

    const grouped = regroupIncrementally(EMPTY_GROUPING_CACHE, rows.map(toSegment));

    expect(grouped.sentences).toHaveLength(2);
  });

  it('keeps malformed and conflicting capture keys in the keyless compatibility lane', () => {
    const segments = [
      syntheticCapturedRow('row-a', 'turn-malformed'),
      syntheticCapturedRow(
        'row-b',
        'turn-00000000000000000000000000000001',
        'turn-00000000000000000000000000000002'
      ),
    ].map(toSegment);

    expect(segments.map(backendTurnKey)).toEqual([null, null]);
    expect(regroupIncrementally(EMPTY_GROUPING_CACHE, segments).sentences).toHaveLength(1);
  });
});

/**
 * Hand the grouper the same object back for a row this frame did not change.
 *
 * `regroupIncrementally` finds its resume point by *reference* equality
 * (`incrementalGrouping.ts:41`), and the store deliberately keeps the previous
 * object for every unchanged row so one repaired row does not reconcile the
 * whole caption list (`useTranscript.ts:349-366`, LUM-0191). The two existing
 * replays map each frame to fresh objects, which makes `common` zero at every
 * frame: no sentence is ever reused and `establishedBreaks` then carries
 * *every* known break rather than only the ones inside the rebuilt region —
 * strictly more break-stickiness than production has, which is the wrong
 * direction for a gate about breaks opening late.
 *
 * Measured both ways before settling on this one: fresh objects per frame give
 * the identical count and identical characters on all three captures, so the
 * numbers below are not an artefact of the interning choice.
 */
function makeSegmentInterner(): (frame: CapturedRow[]) => TranscriptSegment[] {
  let previous = new Map<string, TranscriptSegment>();
  return (frame) => {
    const next = new Map<string, TranscriptSegment>();
    const segments = frame.map((row) => {
      const fresh = toSegment(row);
      const kept = previous.get(row.id);
      const segment = kept && segmentsEqual(kept, fresh) ? kept : fresh;
      next.set(row.id, segment);
      return segment;
    });
    previous = next;
    return segments;
  };
}

/**
 * How many times a committed row that carried no speaker later received one.
 *
 * This is the capability guard, and it is the event that produces the defect:
 * no late attribution, no new break inside a rendered row, nothing for this
 * gate to find. Soniox's capture holds zero, so a green run on Soniox would be
 * a statement about the capture and not about the caption path.
 */
function lateAttributions(frames: CapturedRow[][]): { nullToId: number; idToId: number } {
  let nullToId = 0;
  let idToId = 0;
  let previous = new Map<string, string | null>();
  for (const frame of frames) {
    for (const row of frame) {
      if (!previous.has(row.id)) continue;
      const before = previous.get(row.id) ?? null;
      const after = row.speaker_id ?? null;
      if (before === after) continue;
      if (before === null) nullToId++;
      else if (after !== null) idToId++;
    }
    previous = new Map(frame.map((row) => [row.id, row.speaker_id ?? null]));
  }
  return { nullToId, idToId };
}

/**
 * The fold production runs, not a reduction of it.
 *
 * `LiveTranscript.tsx:366` and `LiveTranscriptPartialLayer.tsx:139` both fold
 * with `isProvisionalRowSpeaker` resolved through `speakerCaptionName`, so an
 * unpromoted cluster — which carries a perfectly ordinary id — folds as well.
 * The existing gate folds with `(speakerId) => speakerId == null`
 * (`meetingCaptionQuality.test.ts:117`), a different predicate over the same
 * rows; repairing that file belongs to E6, not here.
 */
function productionFold(roster: Speaker[]): (sentences: Sentence[]) => Sentence[] {
  const nameMap = buildSpeakerNameMap(roster);
  const order = stableSpeakerOrder(roster);
  return (sentences) =>
    coalesceTrailingProvisionalTurn(sentences, (speakerId) =>
      isProvisionalRowSpeaker(speakerId, (id) => speakerCaptionName(id, nameMap, order))
    );
}

interface RowRewrite {
  frame: number;
  id: string;
  /** True when `after` is a prefix of `before`: the tail was simply dropped. */
  tailDropped: boolean;
  removed: number;
  lost: string;
  gained: string;
}

/** Replay every frame through the shipped grouper and the production fold. */
function replay(frames: CapturedRow[][], roster: Speaker[]) {
  const fold = productionFold(roster);
  const intern = makeSegmentInterner();
  // Persistent across frames, as the live surface keeps it
  // (`useIncrementalGroupedSentences.ts:22`). A fresh cache per frame would
  // discard `establishedBreaks` and measure a path nothing ships.
  let cache = EMPTY_GROUPING_CACHE;
  let previous = new Map<string, string>();
  const rewrites: RowRewrite[] = [];
  let charsRemoved = 0;

  for (const [index, frame] of frames.entries()) {
    cache = regroupIncrementally(cache, intern(frame));
    const now = new Map<string, string>();
    for (const sentence of fold(cache.sentences)) {
      const after = sentence.text;
      now.set(sentence.id, after);
      const before = previous.get(sentence.id);
      if (before === undefined) continue;
      // The whole contract, stated once: a row a reader has already read may
      // only ever grow. Keyed on `sentence.id` and not on the text — keying on
      // the text makes this vacuous, because a live row's text changes every
      // frame, and that mistake has already been made in this repository
      // (`meetingCaptionQuality.test.ts:216-218`).
      if (after.startsWith(before)) continue;
      let common = 0;
      while (common < before.length && before[common] === after[common]) common++;
      charsRemoved += Math.max(0, before.length - common);
      rewrites.push({
        frame: index,
        id: sentence.id,
        tailDropped: before.startsWith(after),
        removed: before.length - common,
        lost: before.slice(common),
        gained: after.slice(common),
      });
    }
    previous = now;
  }
  return { rewrites, charsRemoved };
}

const VENDORS = ['speechmatics', 'soniox', 'elevenlabs'] as const;

/** Which vendors could express D1-A at all, for the suite-level guard below. */
const capability = new Map<string, number>();

for (const vendor of VENDORS) {
  const freshResult = loadMeetingEvidenceCapture<CapturedRow, Speaker>(CAPTURE_DIR, vendor);
  const fresh = freshResult.status === 'verified' ? freshResult.capture : null;
  const frames = fresh?.rows ?? loadFrames(vendor);
  const roster = fresh?.speakers ?? loadSpeakers(vendor);
  const partialFinalCapability = evidenceCapability(fresh, 'partial_to_final_handoff');
  const ledgerLateCapability = evidenceCapability(fresh, 'late_attribution');
  const late = frames ? lateAttributions(frames) : { nullToId: 0, idToId: 0 };
  if (frames && roster) capability.set(vendor, late.nullToId);

  if (!fresh) {
    console.warn(
      `[${vendor}] FRESH CAPTURE UNMEASURED: ${freshResult.status === 'unmeasured' ? freshResult.reason : 'capture unavailable'}. Fixed-name legacy artifacts remain diagnostic-only and cannot pass a fresh-vendor lane.`
    );
  }

  if (frames && roster && late.nullToId === 0) {
    // Loud, and at collection time, because a skipped test is one silent number
    // in the summary line. This run has published four green results that came
    // from evidence which could not express the defect being certified; a
    // capture that cannot see D1-A has to announce itself.
    console.warn(
      `[${vendor}] D1-A NOT MEASURED: 0 late attributions in ${frames.length} frames ` +
        `(${late.idToId} id->id changes). No committed row's speaker ever resolves in this ` +
        `capture, so no new break can open inside a rendered row. ${vendor} SKIPPED, not passed.`
    );
  }

  if (!partialFinalCapability.measurable) {
    console.warn(
      `[${vendor}] PARTIAL→FINAL HANDOFF UNMEASURED: ${partialFinalCapability.reason}. ` +
        `${vendor}-meeting-evidence.json must come from the same fresh generation as the row capture. SKIPPED, not passed.`
    );
  }
  if (!ledgerLateCapability.measurable) {
    console.warn(
      `[${vendor}] LEDGER LATE ATTRIBUTION UNMEASURED: ${ledgerLateCapability.reason}. The legacy row-derived D1-A lane below remains available, but it does not prove ordered partial→final ownership. SKIPPED, not passed.`
    );
  }

  describe.skipIf(!partialFinalCapability.measurable)(
    `${vendor}, ordered partial/final evidence contract`,
    () => {
      it('contains the ordered tokenized events needed to measure a handoff', () => {
        const captured = fresh?.manifest as MeetingEvidenceManifest;
        expect(captured.counts.partials).toBeGreaterThan(0);
        expect(captured.counts.finals).toBeGreaterThan(0);
        expect(
          captured.events.every(
            (event, index) =>
              event.sequence === index &&
              (index === 0 ||
                event.elapsed_ms >= (captured.events[index - 1]?.elapsed_ms ?? Number.MAX_VALUE))
          ),
          'partial/final evidence is not a total elapsed-time order'
        ).toBe(true);
        const tokens = captured.events.flatMap((event) => event.text_tokens ?? []);
        expect(tokens.length).toBeGreaterThan(0);
        expect(
          tokens.every((token) => /^w\d{4,}$/.test(token)),
          'the ledger exposed something other than bounded session-local word tokens'
        ).toBe(true);
      });
    }
  );

  describe.skipIf(!ledgerLateCapability.measurable)(
    `${vendor}, fresh generation-bound late-attribution evidence`,
    () => {
      it('recomputes a real transition from the verified row frames', () => {
        expect(evidenceCapability(fresh, 'late_attribution').measurable).toBe(true);
      });
    }
  );

  describe.skipIf(!frames || !roster)(
    `${vendor}, ${fresh ? 'fresh verified' : 'LEGACY DIAGNOSTIC'}, caption row stability under late attribution`,
    () => {
      it.skipIf(late.nullToId === 0)(
        `a row a reader already read never loses its tail (${late.nullToId} late attributions)`,
        () => {
          const captured = frames as CapturedRow[][];
          const speakers = roster as Speaker[];

          // Belt and braces with the `skipIf` above. If the guard is ever
          // loosened or the capture regenerated smaller, this refuses to let
          // the test pass on a capture with nothing in it to find.
          expect(
            late.nullToId,
            `no committed row in the ${vendor} capture ever received a speaker late`
          ).toBeGreaterThan(0);

          const { rewrites, charsRemoved } = replay(captured, speakers);

          // The baseline is whatever this prints, recorded rather than asserted.
          // Two independent measurements of a neighbouring metric in this run
          // disagreed (8/3/4 against 8/0/2), so a hard-coded expected count
          // would pin one measurement's opinion as the contract.
          console.info(
            `[${vendor}] frames=${captured.length} lateAttributions=${late.nullToId} ` +
              `rowRewrites=${rewrites.length} charsRemoved=${charsRemoved} ` +
              `tailDropped=${rewrites.filter((e) => e.tailDropped).length}`
          );
          for (const event of rewrites.slice(0, 5)) {
            console.info(
              `[${vendor}] frame ${event.frame} row ${event.id}: -${event.removed} chars\n` +
                `  vanished: ${JSON.stringify(event.lost)}\n` +
                `  replaced by: ${JSON.stringify(event.gained)}`
            );
          }

          expect(
            rewrites
              .slice(0, 5)
              .map((e) => `frame ${e.frame}: -${e.removed} chars, lost "${e.lost.slice(0, 60)}"`),
            'a row a reader already read lost its tail'
          ).toEqual([]);
        },
        120_000
      );
    }
  );
}

/**
 * Every vendor above can skip — for a missing capture, or for a capture holding
 * no late attribution — and a run where all three skipped would print no
 * failures at all. A gate that can go quiet on an empty fixture directory is
 * the failure mode this file exists to avoid, so the directory itself is
 * checked here.
 */
/**
 * `.qa-fixtures/` is git-ignored, so a clean checkout — every CI run — has no
 * capture directory at all and this guard can never pass there. That is a
 * different fact from the one it exists to catch. Captures present but none
 * expressing D1-A means the lane went quiet on evidence it should have had, and
 * still fails. No capture directory means the paid lane simply did not run here,
 * which the per-vendor UNMEASURED warnings above already say out loud.
 */
const CAPTURE_DIR_PRESENT = existsSync(CAPTURE_DIR);

it.skipIf(!CAPTURE_DIR_PRESENT && capability.size === 0)(
  'at least one committed capture can express D1-A',
  () => {
    const counts = [...capability.entries()].map(([vendor, count]) => `${vendor}:${count}`);
    const perCapture = counts.join(', ') || 'no capture loaded';
    expect(
      counts.filter((entry) => !entry.endsWith(':0')),
      `D1-A unmeasured on every vendor: no capture holds a late attribution (${perCapture})`
    ).not.toEqual([]);
  }
);

function syntheticFreshCapture() {
  const generation = '0123456789abcdef0123456789abcdef';
  const rows = Buffer.from(
    JSON.stringify([
      [{ id: 'row-a', speaker_id: null, turn_key: 'turn-a' }],
      [{ id: 'row-a', speaker_id: 'speaker-a', turn_key: 'turn-a' }],
    ])
  );
  const speakerFrames = Buffer.from(JSON.stringify([[], [{ id: 'speaker-a' }]]));
  const speakers = Buffer.from(JSON.stringify([{ id: 'speaker-a' }]));
  const manifest: MeetingEvidenceManifest = {
    schema_version: 1,
    vendor: 'soniox',
    generation_id: generation,
    fixture: {
      id: MEETING_FIXTURE_ID,
      pcm_sha256: MEETING_FIXTURE_PCM_SHA256,
      sample_format: 'pcm_s16le',
      sample_rate_hz: 16_000,
      channels: 1,
      samples: 1_920_000,
      duration_ms: 120_000,
    },
    events_truncated: false,
    invalid_payloads: 0,
    dropped_events: 0,
    event_delivery_barrier: {
      event: EVIDENCE_BARRIER_EVENT,
      sentinel: EVIDENCE_BARRIER_SENTINEL,
      stream_joined: true,
      observed_after_join: true,
      sequence: 4,
    },
    artifacts: {
      rows: artifactEvidence(`soniox-meeting-${generation}-rows.json`, rows, 2),
      speaker_frames: artifactEvidence(
        `soniox-meeting-${generation}-speaker-frames.json`,
        speakerFrames,
        2
      ),
      speakers: artifactEvidence(`soniox-meeting-${generation}-speakers.json`, speakers, 1),
    },
    counts: { events: 5, partials: 1, finals: 1, frames: 2, late_attributions: 1 },
    capabilities: {
      partial_to_final_handoff: { measurable: true, reason: 'synthetic' },
      late_attribution: { measurable: true, reason: 'synthetic' },
      displayed_unknown_dwell: { measurable: true, reason: 'synthetic' },
      asr_recalled_short_interjection_ownership: { measurable: false, reason: 'truth required' },
      provider_boundary_evidence: { measurable: false, reason: 'not captured' },
      local_acoustic_evidence: { measurable: false, reason: 'not captured' },
      stable_turn_membership: { measurable: true, reason: 'synthetic' },
    },
    row_memberships: [{ row_token: 'r0001', turn_key: 't0001' }],
    events: [
      {
        sequence: 0,
        elapsed_ms: 100,
        kind: 'partial',
        text_tokens: ['w0001', 'w0002'],
        turn_key: 't0001',
      },
      {
        sequence: 1,
        elapsed_ms: 200,
        kind: 'final',
        text_tokens: ['w0001', 'w0002'],
        row_token: 'r0001',
        turn_key: 't0001',
      },
      { sequence: 2, elapsed_ms: 240, kind: 'frame', frame_index: 0 },
      { sequence: 3, elapsed_ms: 480, kind: 'frame', frame_index: 1 },
      { sequence: 4, elapsed_ms: 500, kind: 'barrier' },
    ],
  };
  return {
    manifest,
    bytes: {
      [manifest.artifacts.rows.file]: rows,
      [manifest.artifacts.speaker_frames.file]: speakerFrames,
      [manifest.artifacts.speakers.file]: speakers,
    },
  };
}

function syntheticBoundaryPipelineV2Capture() {
  const fixture = syntheticFreshCapture();
  const manifest = fixture.manifest as unknown as Record<string, unknown>;
  manifest.schema_version = 2;
  manifest.boundary_pipeline = {
    candidate_recorded: 2,
    candidate_confirmed: 1,
    candidate_expired: 1,
    admission_rejected_rate: 1,
    admitted: 1,
    admitted_deferred: 0,
    deferred_expired: 0,
    queue_offered: 1,
    queue_accepted: 1,
    queue_dropped: 0,
    jobs_consumed_current: 1,
    jobs_consumed_stale: 0,
    inference_entered: 1,
    inference_with_embeddings: 1,
    inference_empty: 0,
    inference_error: 0,
    plans_offered: 1,
    plans_accepted: 1,
    plans_rejected: 0,
    plans_completed: 1,
    plans_failed: 0,
    commits_attempted: 1,
    commits_succeeded: 1,
    commit_stale_retries: 0,
    commits_rejected: 0,
    committed_row_swaps: 1,
  };
  (manifest.capabilities as Record<string, unknown>).boundary_pipeline_observability = {
    measurable: true,
    reason: 'synthetic fixed counters are terminally accounted',
  };
  return fixture;
}

it('boundary pipeline schema v2 accepts one exact terminal Soniox counter object', () => {
  const fixture = syntheticBoundaryPipelineV2Capture();
  expect(verifyMeetingEvidenceCaptureData('soniox', fixture.manifest, fixture.bytes).status).toBe(
    'verified'
  );
});

it('boundary pipeline review rejects an outstanding candidate as terminal', () => {
  const fixture = syntheticBoundaryPipelineV2Capture();
  const manifest = fixture.manifest as unknown as MeetingEvidenceManifest;
  (manifest.boundary_pipeline as SonioxBoundaryPipelineSnapshot).candidate_recorded = 3;

  expect(verifyMeetingEvidenceCaptureData('soniox', manifest, fixture.bytes).status).toBe(
    'unmeasured'
  );
});

it('boundary pipeline review rejects an outstanding deferred admission as terminal', () => {
  const fixture = syntheticBoundaryPipelineV2Capture();
  const manifest = fixture.manifest as unknown as MeetingEvidenceManifest;
  Object.assign(manifest.boundary_pipeline as SonioxBoundaryPipelineSnapshot, {
    admitted_deferred: 1,
    queue_offered: 0,
    queue_accepted: 0,
    jobs_consumed_current: 0,
    inference_entered: 0,
    inference_with_embeddings: 0,
    plans_offered: 0,
    plans_accepted: 0,
    plans_completed: 0,
    commits_attempted: 0,
    commits_succeeded: 0,
    committed_row_swaps: 0,
  });

  expect(verifyMeetingEvidenceCaptureData('soniox', manifest, fixture.bytes).status).toBe(
    'unmeasured'
  );
});

it('boundary pipeline review accepts one inference with one stale retry', () => {
  const fixture = syntheticBoundaryPipelineV2Capture();
  const manifest = fixture.manifest as unknown as MeetingEvidenceManifest;
  Object.assign(manifest.boundary_pipeline as SonioxBoundaryPipelineSnapshot, {
    plans_offered: 2,
    plans_accepted: 2,
    plans_completed: 2,
    commits_attempted: 2,
    commit_stale_retries: 1,
  });

  expect(verifyMeetingEvidenceCaptureData('soniox', manifest, fixture.bytes).status).toBe(
    'verified'
  );
});

it('boundary pipeline observability stays consumer-unmeasured for schema v1', () => {
  const fixture = syntheticFreshCapture();
  const result = verifyMeetingEvidenceCaptureData('soniox', fixture.manifest, fixture.bytes);
  expect(result.status).toBe('verified');
  expect(
    evidenceCapability(
      result.status === 'verified' ? result.capture : null,
      'boundary_pipeline_observability'
    )
  ).toEqual({
    measurable: false,
    reason: 'boundary_pipeline_observability capability is unmeasured by the producer',
  });
});

it('boundary pipeline schema v2 accepts null only for a non-Soniox unmeasured lane', () => {
  const fixture = syntheticBoundaryPipelineV2Capture();
  const manifest = fixture.manifest as unknown as MeetingEvidenceManifest;
  manifest.vendor = 'speechmatics';
  manifest.boundary_pipeline = null;
  manifest.capabilities.boundary_pipeline_observability = {
    measurable: false,
    reason: 'not a Soniox session',
  };
  const renamedBytes: Record<string, Uint8Array> = {};
  for (const artifact of [
    manifest.artifacts.rows,
    manifest.artifacts.speaker_frames,
    manifest.artifacts.speakers,
  ]) {
    const oldFile = artifact.file;
    artifact.file = oldFile.replace('soniox-meeting-', 'speechmatics-meeting-');
    renamedBytes[artifact.file] = fixture.bytes[oldFile] as Uint8Array;
  }

  const result = verifyMeetingEvidenceCaptureData('speechmatics', manifest, renamedBytes);
  expect(result.status).toBe('verified');
  expect(
    evidenceCapability(
      result.status === 'verified' ? result.capture : null,
      'boundary_pipeline_observability'
    ).measurable
  ).toBe(false);
});

it('boundary pipeline schema v2 verifies but leaves outstanding accepted work unmeasured', () => {
  const fixture = syntheticBoundaryPipelineV2Capture();
  const manifest = fixture.manifest as unknown as MeetingEvidenceManifest;
  Object.assign(manifest.boundary_pipeline as Record<string, unknown>, {
    jobs_consumed_current: 0,
    inference_entered: 0,
    inference_with_embeddings: 0,
    plans_offered: 0,
    plans_accepted: 0,
    plans_completed: 0,
    commits_attempted: 0,
    commits_succeeded: 0,
    committed_row_swaps: 0,
  });
  manifest.capabilities.boundary_pipeline_observability = {
    measurable: false,
    reason: 'accepted work remains outstanding',
  };

  const result = verifyMeetingEvidenceCaptureData('soniox', manifest, fixture.bytes);
  expect(result.status).toBe('verified');
  expect(
    evidenceCapability(
      result.status === 'verified' ? result.capture : null,
      'boundary_pipeline_observability'
    ).measurable
  ).toBe(false);
});

it.each([
  [
    'top-level key',
    (manifest: Record<string, unknown>) => {
      manifest.identity = 'forbidden';
    },
  ],
  [
    'capability key',
    (manifest: Record<string, unknown>) => {
      (manifest.capabilities as Record<string, unknown>).identity = 'forbidden';
    },
  ],
  [
    'event key',
    (manifest: Record<string, unknown>) => {
      ((manifest.events as Record<string, unknown>[])[0] as Record<string, unknown>).identity =
        'forbidden';
    },
  ],
])('boundary pipeline schema v2 rejects an unknown %s', (_label, mutate) => {
  const fixture = syntheticBoundaryPipelineV2Capture();
  mutate(fixture.manifest as unknown as Record<string, unknown>);
  expect(verifyMeetingEvidenceCaptureData('soniox', fixture.manifest, fixture.bytes).status).toBe(
    'unmeasured'
  );
});

it.each([
  [
    'unknown counter',
    (counts: Record<string, unknown>) => {
      counts.identity = 'forbidden';
    },
  ],
  [
    'missing counter',
    (counts: Record<string, unknown>) => {
      Reflect.deleteProperty(counts, 'queue_dropped');
    },
  ],
  [
    'string counter',
    (counts: Record<string, unknown>) => {
      counts.queue_dropped = '0';
    },
  ],
  [
    'fraction counter',
    (counts: Record<string, unknown>) => {
      counts.queue_dropped = 0.5;
    },
  ],
  [
    'negative counter',
    (counts: Record<string, unknown>) => {
      counts.queue_dropped = -1;
    },
  ],
  [
    'over-limit counter',
    (counts: Record<string, unknown>) => {
      counts.queue_dropped = 2_000_001;
    },
  ],
  [
    'unsafe counter',
    (counts: Record<string, unknown>) => {
      counts.queue_dropped = Number.MAX_SAFE_INTEGER + 1;
    },
  ],
])('boundary pipeline schema v2 rejects a %s', (_label, mutate) => {
  const fixture = syntheticBoundaryPipelineV2Capture();
  mutate(
    (fixture.manifest as unknown as { boundary_pipeline: Record<string, unknown> })
      .boundary_pipeline
  );
  expect(verifyMeetingEvidenceCaptureData('soniox', fixture.manifest, fixture.bytes).status).toBe(
    'unmeasured'
  );
});

it.each([
  ['queue partition', { queue_dropped: 1 }],
  ['consume subset', { jobs_consumed_stale: 1 }],
  ['inference partition', { inference_empty: 1 }],
  ['plan partition', { plans_rejected: 1 }],
  ['commit partition', { commits_rejected: 1 }],
  ['row-swap cap', { committed_row_swaps: 65 }],
])('boundary pipeline schema v2 rejects impossible %s totals', (_label, mutation) => {
  const fixture = syntheticBoundaryPipelineV2Capture();
  Object.assign(
    (fixture.manifest as unknown as { boundary_pipeline: Record<string, unknown> })
      .boundary_pipeline,
    mutation
  );
  expect(verifyMeetingEvidenceCaptureData('soniox', fixture.manifest, fixture.bytes).status).toBe(
    'unmeasured'
  );
});

it('a legacy row capture cannot masquerade as a verified fresh capture', () => {
  expect(evidenceCapability(null, 'partial_to_final_handoff')).toEqual({
    measurable: false,
    reason: 'verified fresh capture absent',
  });
  expect(evidenceCapability(null, 'late_attribution').measurable).toBe(false);
});

it('a stale manifest cannot accept a changed artifact from another generation', () => {
  const fixture = syntheticFreshCapture();
  fixture.bytes[fixture.manifest.artifacts.rows.file] = Buffer.from('[]');
  expect(verifyMeetingEvidenceCaptureData('soniox', fixture.manifest, fixture.bytes)).toEqual({
    status: 'unmeasured',
    reason: 'artifact size/digest mismatch',
  });
});

it.each([
  ['keyless common tokens', undefined, undefined, ['w0001', 'w0001'], ['w0001', 'w0002']],
  ['mismatched keys', 't0001', 't0002', ['w0001', 'w0002'], ['w0001', 'w0002']],
  ['unrelated text', 't0001', 't0001', ['w0001', 'w0002'], ['w0003', 'w0004']],
])('%s cannot masquerade as a measurable handoff', (_label, partialKey, finalKey, a, b) => {
  const fixture = syntheticFreshCapture();
  const { turn_key: _partialTurnKey, ...partial } = fixture.manifest.events[0] as NonNullable<
    (typeof fixture.manifest.events)[number]
  >;
  fixture.manifest.events[0] = {
    ...partial,
    text_tokens: a,
    ...(partialKey ? { turn_key: partialKey } : {}),
  };
  const { turn_key: _finalTurnKey, ...finalEvent } = fixture.manifest.events[1] as NonNullable<
    (typeof fixture.manifest.events)[number]
  >;
  fixture.manifest.events[1] = {
    ...finalEvent,
    text_tokens: b,
    ...(finalKey ? { turn_key: finalKey } : {}),
  };
  const result = verifyMeetingEvidenceCaptureData('soniox', fixture.manifest, fixture.bytes);
  expect(result.status).toBe('verified');
  const capture = result.status === 'verified' ? result.capture : null;
  expect(evidenceCapability(capture, 'partial_to_final_handoff')).toEqual({
    measurable: false,
    reason: 'no keyed correlated handoff',
  });
});

it('one row changing its turn key makes stable membership unmeasured', () => {
  const fixture = syntheticFreshCapture();
  const changed = Buffer.from(
    JSON.stringify([
      [{ id: 'row-a', speaker_id: null, turn_key: 'turn-a' }],
      [{ id: 'row-a', speaker_id: 'speaker-a', turn_key: 'turn-b' }],
    ])
  );
  fixture.manifest.artifacts.rows = artifactEvidence(
    fixture.manifest.artifacts.rows.file,
    changed,
    2
  );
  fixture.bytes[fixture.manifest.artifacts.rows.file] = changed;
  const result = verifyMeetingEvidenceCaptureData('soniox', fixture.manifest, fixture.bytes);
  expect(result.status).toBe('verified');
  const capture = result.status === 'verified' ? result.capture : null;

  expect(evidenceCapability(capture, 'stable_turn_membership')).toEqual({
    measurable: false,
    reason: 'stable keyed final/row membership is not proven',
  });
});

it('a final token pair absent from serialized row membership is unmeasured', () => {
  const fixture = syntheticFreshCapture();
  fixture.manifest.events[1] = {
    ...(fixture.manifest.events[1] as MeetingEvidenceManifest['events'][number]),
    row_token: 'r9999',
    turn_key: 't9999',
  };
  const result = verifyMeetingEvidenceCaptureData('soniox', fixture.manifest, fixture.bytes);
  expect(result.status).toBe('verified');
  const capture = result.status === 'verified' ? result.capture : null;
  expect(evidenceCapability(capture, 'stable_turn_membership').measurable).toBe(false);
});

it.each(['duplicate barrier', 'transcript after barrier'])(
  '%s makes ordered event capabilities unmeasured',
  (mutation) => {
    const fixture = syntheticFreshCapture();
    if (mutation === 'duplicate barrier') {
      fixture.manifest.events.push({ sequence: 5, elapsed_ms: 510, kind: 'barrier' });
    } else {
      fixture.manifest.events.push({
        sequence: 5,
        elapsed_ms: 510,
        kind: 'final',
        text_tokens: ['w0001', 'w0002'],
        row_token: 'r0001',
        turn_key: 't0001',
      });
      fixture.manifest.counts.finals++;
    }
    fixture.manifest.counts.events++;
    const result = verifyMeetingEvidenceCaptureData('soniox', fixture.manifest, fixture.bytes);
    expect(result.status).toBe('verified');
    const capture = result.status === 'verified' ? result.capture : null;
    expect(evidenceCapability(capture, 'partial_to_final_handoff')).toEqual({
      measurable: false,
      reason: 'event barrier unmeasured',
    });
    expect(evidenceCapability(capture, 'stable_turn_membership').measurable).toBe(false);
  }
);

it.each([null, 7, 'manifest', { artifacts: null }])(
  'hostile manifest shape %# fails closed',
  (manifest) => {
    expect(verifyMeetingEvidenceCaptureData('soniox', manifest, null).status).toBe('unmeasured');
  }
);

it('malformed event tokens and a malformed row mixed with valid data fail closed', () => {
  const badTokens = syntheticFreshCapture();
  (badTokens.manifest.events[0] as unknown as { text_tokens: unknown }).text_tokens = null;
  expect(
    verifyMeetingEvidenceCaptureData('soniox', badTokens.manifest, badTokens.bytes)
  ).toMatchObject({ status: 'unmeasured', reason: 'event ledger shape is invalid' });

  const badRows = syntheticFreshCapture();
  const bytes = Buffer.from(
    JSON.stringify([
      [{ id: 'row-a', speaker_id: null, turn_key: 'turn-a' }, null],
      [{ id: 'row-a', speaker_id: 'speaker-a', turn_key: 'turn-a' }],
    ])
  );
  badRows.manifest.artifacts.rows = artifactEvidence(
    badRows.manifest.artifacts.rows.file,
    bytes,
    2
  );
  badRows.bytes[badRows.manifest.artifacts.rows.file] = bytes;
  expect(verifyMeetingEvidenceCaptureData('soniox', badRows.manifest, badRows.bytes)).toMatchObject(
    { status: 'unmeasured', reason: 'artifact rows or frame counts are invalid' }
  );
});

function temporaryCaptureDirectory(): { root: string; captureDir: string } {
  const root = mkdtempSync(join(tmpdir(), 'lumen-meeting-evidence-'));
  const captureDir = join(root, '.qa-fixtures', 'live-sequence');
  mkdirSync(captureDir, { recursive: true });
  return { root, captureDir };
}

function writeSyntheticCapture(
  captureDir: string,
  fixture: ReturnType<typeof syntheticFreshCapture>
): void {
  for (const artifact of [
    fixture.manifest.artifacts.rows,
    fixture.manifest.artifacts.speaker_frames,
    fixture.manifest.artifacts.speakers,
  ]) {
    writeFileSync(resolve(captureDir, artifact.file), fixture.bytes[artifact.file] as Uint8Array);
  }
  writeFileSync(
    resolve(captureDir, 'soniox-meeting-evidence.json'),
    JSON.stringify(fixture.manifest)
  );
}

it('a fourth traversal artifact is rejected before fixed-tuple artifact I/O', () => {
  const { root, captureDir } = temporaryCaptureDirectory();
  try {
    const fixture = syntheticFreshCapture();
    const target = resolve(root, 'private-target.json');
    const targetBytes = Buffer.from('private-looking-target-content');
    writeFileSync(target, targetBytes);
    const artifacts = fixture.manifest.artifacts as unknown as Record<string, unknown>;
    artifacts.private = artifactEvidence('../../private-target.json', targetBytes, 1);
    writeSyntheticCapture(captureDir, fixture);
    const result = loadMeetingEvidenceCapture(captureDir, 'soniox');
    expect(result).toEqual({ status: 'unmeasured', reason: 'manifest artifact set is invalid' });
    expect(readFileSync(target)).toEqual(targetBytes);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

it.each(['qa parent', 'live directory', 'manifest', 'rows artifact'])(
  'a symlinked %s fails closed without changing its target',
  (mutation) => {
    const root = mkdtempSync(join(tmpdir(), 'lumen-meeting-evidence-symlink-'));
    const qaDir = resolve(root, '.qa-fixtures');
    const captureDir = resolve(qaDir, 'live-sequence');
    const targetDir = resolve(root, 'outside');
    const targetFile = resolve(root, 'outside-target');
    const targetBytes = Buffer.from('private-looking-target-content');
    try {
      mkdirSync(targetDir);
      writeFileSync(targetFile, targetBytes);
      const fixture = syntheticFreshCapture();
      if (mutation === 'qa parent') {
        symlinkSync(targetDir, qaDir);
      } else {
        mkdirSync(qaDir);
        if (mutation === 'live directory') {
          symlinkSync(targetDir, captureDir);
        } else {
          mkdirSync(captureDir);
          if (mutation === 'manifest') {
            symlinkSync(targetFile, resolve(captureDir, 'soniox-meeting-evidence.json'));
          } else {
            writeSyntheticCapture(captureDir, fixture);
            rmSync(resolve(captureDir, fixture.manifest.artifacts.rows.file));
            symlinkSync(targetFile, resolve(captureDir, fixture.manifest.artifacts.rows.file));
          }
        }
      }
      const result = loadMeetingEvidenceCapture(captureDir, 'soniox');
      expect(result.status).toBe('unmeasured');
      expect(result.status === 'unmeasured' ? result.reason : '').not.toContain('private-looking');
      expect(readFileSync(targetFile)).toEqual(targetBytes);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  }
);

it.each(['manifest', 'rows artifact'])(
  'an oversized %s is rejected before allocation',
  (mutation) => {
    const { root, captureDir } = temporaryCaptureDirectory();
    try {
      const fixture = syntheticFreshCapture();
      writeSyntheticCapture(captureDir, fixture);
      const path =
        mutation === 'manifest'
          ? resolve(captureDir, 'soniox-meeting-evidence.json')
          : resolve(captureDir, fixture.manifest.artifacts.rows.file);
      truncateSync(
        path,
        (mutation === 'manifest' ? MAX_MEETING_EVIDENCE_MANIFEST_BYTES : MAX_MEETING_ROWS_BYTES) + 1
      );
      const result = loadMeetingEvidenceCapture(captureDir, 'soniox');
      expect(result.status).toBe('unmeasured');
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  }
);

it('private-looking invalid manifest JSON fails with a content-free reason', () => {
  const { root, captureDir } = temporaryCaptureDirectory();
  try {
    writeFileSync(
      resolve(captureDir, 'soniox-meeting-evidence.json'),
      'private-looking-invalid-json'
    );
    expect(loadMeetingEvidenceCapture(captureDir, 'soniox')).toEqual({
      status: 'unmeasured',
      reason: 'manifest JSON is invalid',
    });
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

it('private-looking invalid artifact JSON fails with a content-free reason', () => {
  const { root, captureDir } = temporaryCaptureDirectory();
  try {
    const fixture = syntheticFreshCapture();
    const privateInvalid = Buffer.from('private-looking-invalid-artifact-json');
    fixture.manifest.artifacts.rows = artifactEvidence(
      fixture.manifest.artifacts.rows.file,
      privateInvalid,
      2
    );
    fixture.bytes[fixture.manifest.artifacts.rows.file] = privateInvalid;
    writeSyntheticCapture(captureDir, fixture);
    expect(loadMeetingEvidenceCapture(captureDir, 'soniox')).toEqual({
      status: 'unmeasured',
      reason: 'capture artifact JSON is invalid',
    });
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

describe('cross-vendor immutable membership acceptance', () => {
  it.each(CROSS_VENDOR_LIVE_ACCEPTANCE_VENDORS)(
    '%s preserves immutable membership and terminal ordering in schema v1 and v2',
    (vendor) => {
      const legacy = scoreCrossVendorAcceptance(
        createCrossVendorAcceptanceFixture(vendor, { schemaVersion: 1 })
      );
      const current = scoreCrossVendorAcceptance(
        createCrossVendorAcceptanceFixture(vendor, { schemaVersion: 2 })
      );

      expect(legacy.verdict).toBe('pass');
      expect(legacy.checks.schema_compatibility.status).toBe('pass');
      expect(current.verdict).toBe('pass');
      expect(current.checks.schema_compatibility.status).toBe('pass');
      expect(current.checks.evidence_contract.status).toBe('pass');
      expect(current.checks.stable_membership.status).toBe('pass');
      expect(current.checks.late_attribution.status).toBe('pass');
      expect(current.checks.partial_final_terminal.status).toBe('pass');
    }
  );

  it.each(
    CROSS_VENDOR_LIVE_ACCEPTANCE_VENDORS.flatMap(
      (vendor) =>
        [
          [vendor, 'stable_membership_unmeasured', 'stable_membership'],
          [vendor, 'invalid_turn_key', 'stable_membership'],
          [vendor, 'late_attribution_rekeys', 'late_attribution'],
          [vendor, 'reconnect_scope_reused', 'reconnect_isolation'],
          [vendor, 'partial_final_reflow', 'partial_final_terminal'],
          [vendor, 'post_terminal_event', 'partial_final_terminal'],
          [vendor, 'duplicate_final_omits_row', 'stable_membership'],
          [vendor, 'final_text_drift', 'stable_membership'],
          [vendor, 'final_order_swapped', 'stable_membership'],
          [vendor, 'missing_attribution_event', 'late_attribution'],
          [vendor, 'mismatched_attribution_event', 'late_attribution'],
          [vendor, 'misordered_attribution_event', 'late_attribution'],
          [vendor, 'schema_v3', 'schema_compatibility'],
          [vendor, 'schema_extra_key', 'schema_compatibility'],
        ] as const
    )
  )('%s rejects %s at %s', (vendor, defect, failedCheck) => {
    const score = scoreCrossVendorAcceptance(
      createCrossVendorAcceptanceFixture(vendor, { defect })
    );

    expect(score.verdict).toBe('fail');
    expect(score.failedChecks).toContain(failedCheck);
  });
});
