import { existsSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import type { Speaker } from '../hooks/useSpeakers.js';
import { buildSpeakerNameMap } from '../hooks/useSpeakers.js';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { EMPTY_GROUPING_CACHE, regroupIncrementally } from './incrementalGrouping.js';
import {
  isProvisionalRowSpeaker,
  speakerCaptionName,
  stableSpeakerOrder,
} from './speakerDisplay.js';
import type { Sentence } from './transcript.js';
import { segmentsEqual } from './transcriptCursor.js';
import { coalesceTrailingProvisionalTurn } from './transcriptTailView.js';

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

interface CapturedRow {
  id: string;
  meeting_id: string;
  start_ms: number;
  end_ms: number;
  text: string;
  language: string | null;
  speaker_id: string | null;
  speaker_updated_at: number | null;
  speaker_update_reason: string | null;
}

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

const toSegment = (row: CapturedRow): TranscriptSegment => ({
  id: row.id,
  meeting_id: row.meeting_id,
  start_ms: row.start_ms,
  end_ms: row.end_ms,
  text: row.text,
  language: row.language,
  speaker_id: row.speaker_id,
  speaker_updated_at: row.speaker_updated_at,
  speaker_update_reason: row.speaker_update_reason,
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
  const frames = loadFrames(vendor);
  const roster = loadSpeakers(vendor);
  const late = frames ? lateAttributions(frames) : { nullToId: 0, idToId: 0 };
  if (frames && roster) capability.set(vendor, late.nullToId);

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

  describe.skipIf(!frames || !roster)(
    `${vendor}, caption row stability under late attribution`,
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
it('at least one committed capture can express D1-A', () => {
  const counts = [...capability.entries()].map(([vendor, count]) => `${vendor}:${count}`);
  const perCapture = counts.join(', ') || 'no capture loaded';
  expect(
    counts.filter((entry) => !entry.endsWith(':0')),
    `D1-A unmeasured on every vendor: no capture holds a late attribution (${perCapture})`
  ).not.toEqual([]);
});
