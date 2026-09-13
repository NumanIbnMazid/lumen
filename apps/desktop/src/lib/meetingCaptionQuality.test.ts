import { existsSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import type { Speaker } from '../hooks/useSpeakers.js';
import { buildSpeakerNameMap, speakerIsProvisional } from '../hooks/useSpeakers.js';
import {
  CROSS_VENDOR_LIVE_ACCEPTANCE_VENDORS,
  createCrossVendorAcceptanceFixture,
  scoreCrossVendorAcceptance,
} from './crossVendorLiveAcceptance.testSupport.js';
import { EMPTY_GROUPING_CACHE, regroupIncrementally } from './incrementalGrouping.js';
import {
  type CapturedTranscriptRow,
  MEETING_VENDORS,
  capturedRowToTranscriptSegment,
  evidenceCapability,
  loadMeetingEvidenceCapture,
} from './meetingEvidenceCapture.testSupport.js';
import {
  UNKNOWN_SPEAKER_LABEL,
  isProvisionalRowSpeaker,
  speakerCaptionName,
  speakerNumberingOrder,
} from './speakerDisplay.js';
import type { Sentence } from './transcript.js';
import { coalesceTrailingProvisionalTurn } from './transcriptTailView.js';
import { backendTurnKey } from './transcriptTurns.js';

/**
 * What a reader sees in a real meeting, on every vendor.
 *
 * Four separate reports were missed because every capture used the four-reader
 * LibriSpeech fixture: one voice at a time, long turns, clean boundaries. It
 * cannot show a speaker change mishandled. The AMI slice has 23 speaker changes
 * and 21 of its 36 turns under two seconds, and
 * `transcription::live_vendor_session::*_meeting_attribution_of_turn_openings`
 * drives each vendor against it.
 *
 * Measured on those captures, the raw transcript is full of unattributed
 * fragments — 160–1240 ms, median 400 ms, below the embedder's 1.2 s floor, so
 * no acoustic evidence for them can ever exist. What matters is that none of
 * them reaches the screen as an "Unknown speaker" row.
 *
 * Captures are paid runs and are not committed, so each vendor skips unless its
 * file exists. A green result from a file that is not there is the false
 * evidence this run has been bitten by more than once — so every absence is
 * announced on stderr at collection time, because the default reporter prints
 * "2 skipped" and not *which* two.
 *
 * ## Four questions this file used to ask more weakly than production does
 *
 * Each is repaired below with the reason recorded beside it, because a gate
 * that asks an easier question than the app answers is worse than no gate: it
 * publishes a number nobody can act on.
 *
 * 1. **The fold.** It folded with `(speakerId) => speakerId == null`. Both live
 *    surfaces fold with `isProvisionalRowSpeaker` over the resolved *label*
 *    (`LiveTranscript.tsx:366`, `LiveTranscriptPartialLayer.tsx:139`), which
 *    also catches a row whose cluster the engine never promoted and a row whose
 *    id is missing from the numbering order. The id test is strictly narrower,
 *    and it is narrower in exactly the direction that hides the defect.
 * 2. **The numbering order.** It ordered with `stableSpeakerOrder` over the raw
 *    roster. Production orders with `speakerNumberingOrder` over the
 *    provisional-*filtered* list (`useSpeakers.ts:157-160` →
 *    `LiveTranscript.tsx:347`).
 * 3. **The roster the label resolves against.** The two last-frame tests read
 *    end-of-meeting knowledge, which is the one state in which an unpromoted
 *    cluster cannot exist. They are relabelled as post-meeting checks; the live
 *    question is the per-frame dwell.
 * 4. **The clock — and the retraction of a retraction.** Dwell is scaled by
 *    `CAPTURE_FRAME_MS`, the capture writer's own snapshot cadence. An earlier
 *    pass replaced the hardcoded 120 000 ms with `max(end_ms) ÷ frames` and
 *    published the result as a correction: soniox's worst row "is really
 *    8 583 ms, not ~9.1 s". **That was the error, not the fix.** `max(end_ms)`
 *    is the end of the last word the vendor ever committed, which is the audio
 *    *minus* that vendor's finalization lag — 1 280 ms on speechmatics, 6 840
 *    on soniox, 13 681 on elevenlabs — so it understates the dwell on every
 *    vendor, and most on the vendor that batches finals hardest. All three
 *    captures are the same 120 s AMI slice (`live_vendor_session.rs:1315`,
 *    `:1325`); the old 120 000 ms was right to 0.2 %; 38 frames × 240 ms =
 *    9 120 ms, so **"~9.1 s" was correct all along** and the tickets that say
 *    "about 9.1 seconds" need no correction. The last-committed-word time has
 *    now been mistaken for the capture duration twice in this file. It is not a
 *    clock, and the guard test below is here so it cannot happen a third time.
 *
 * Repairs 1 and 2 changed no number here, and that is itself the finding:
 * every committed `<vendor>-meeting-speakers.json` roster holds four clusters
 * with `match_source` never `provisional`, so the two predicates cannot
 * disagree on the final frame. The alignment is exercised only by the
 * per-frame soniox roster, where cluster A1 *is* provisional for frames 27–65.
 * On the other two vendors it is untested, and the guard test below says so out
 * loud instead of letting the sameness read as agreement.
 */

/**
 * Where the vendor captures are read from.
 *
 * Defaults to the paid captures, and `LUMEN_CAPTURE_DIR` points it somewhere
 * else. That override is what makes an engine fix provable.
 *
 * These captures record the speaker ids the engine assigned *at the moment the
 * vendor session was paid for*, so this suite scores whatever engine was
 * running then, not the one in the tree. Measured 2026-08-19: replaying the
 * same soniox finals through today's pipeline leaves **3** rows unattributed
 * where the committed capture has **5**. The suite could not see that
 * improvement, and equally could not have seen a regression.
 *
 * `scripts/build-meeting-evidence-capture.sh` regenerates the files by
 * replaying the captured finals through today's Rust engine — no vendor key,
 * no network, seconds to run. It writes to a sibling directory on purpose, so
 * it can never overwrite the paid captures it reads; this variable is how the
 * result gets scored:
 *
 *   scripts/build-meeting-evidence-capture.sh
 *   LUMEN_CAPTURE_DIR=.qa-fixtures/live-sequence/regenerated pnpm test
 *
 * Absolute or relative to the repository root.
 */
const capturesFrom = (fallback: string) => {
  const override = process.env.LUMEN_CAPTURE_DIR;
  if (!override) return fallback;
  return resolve(dirname(fileURLToPath(import.meta.url)), '../../../../', override);
};

const CAPTURE_DIR = capturesFrom(
  resolve(dirname(fileURLToPath(import.meta.url)), '../../../../.qa-fixtures/live-sequence')
);

/** The dwell a promoted cluster is allowed to cost a reader, in audio ms. */
const MAX_UNKNOWN_MS = 5_000;

type CapturedRow = CapturedTranscriptRow;

function loadMeeting(vendor: string): CapturedRow[][] | null {
  const path = resolve(CAPTURE_DIR, `${vendor}-meeting-rows.json`);
  if (!existsSync(path)) return null;
  try {
    const frames = JSON.parse(readFileSync(path, 'utf8')) as CapturedRow[][];
    return Array.isArray(frames) && frames.length > 0 ? frames : null;
  } catch {
    return null;
  }
}

/**
 * The speaker list as the app would have received it, captured beside the rows.
 *
 * Without it, this file could only ask "does any row have a null speaker id?",
 * which is not the reported defect. A row whose cluster the engine never
 * promoted carries a perfectly ordinary cluster id and still renders
 * "Unknown speaker", because `buildSpeakerNameMap` maps a provisional cluster
 * onto that sentinel (useSpeakers.ts) and `speakerCaptionName` returns it for
 * any id missing from the visible order.
 *
 * Older captures predate this file. They are paid runs and cannot be
 * regenerated on a whim, so the label assertion skips for them and says so,
 * rather than passing on the weaker question and reading as proof.
 */
function loadSpeakerFrames(vendor: string): Speaker[][] | null {
  const path = resolve(CAPTURE_DIR, `${vendor}-meeting-speaker-frames.json`);
  if (!existsSync(path)) return null;
  try {
    const frames = JSON.parse(readFileSync(path, 'utf8')) as Speaker[][];
    return Array.isArray(frames) && frames.length > 0 ? frames : null;
  } catch {
    return null;
  }
}

function loadSpeakers(vendor: string): Speaker[] | null {
  const path = resolve(CAPTURE_DIR, `${vendor}-meeting-speakers.json`);
  if (!existsSync(path)) return null;
  try {
    const speakers = JSON.parse(readFileSync(path, 'utf8')) as Speaker[];
    return Array.isArray(speakers) && speakers.length > 0 ? speakers : null;
  } catch {
    return null;
  }
}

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

describe('meeting caption capture turn membership', () => {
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
 * The audio one captured frame is worth, read from the writer, not from the data.
 *
 * `feed_realtime_observed` pushes the mixer's 20 ms chunks at realtime pace and
 * snapshots the row list on every twelfth one:
 * `transcription/live_vendor_session.rs:317` (`let tick = RATE / 50`, 20 ms) and
 * `:321` (`if index % 12 == 11`). 20 × 12 = 240 ms. A 120 s slice is 6 000
 * chunks, so it yields 500 cadenced snapshots plus the closing
 * `observe(started.elapsed())` at `:329` — the 501 frames every committed
 * capture has, spanning 500 × 240 ms = 120 000 ms of audio. The leg's own doc
 * comment rounds this to "every ~250 ms" (`:1298`); 240 is the arithmetic.
 *
 * **Two attempts to derive this from the data have both been wrong**, so it is
 * now a cited constant that the data is checked against rather than a number the
 * data produces:
 *
 * - `120 000 / frames.length` = 239.52 ms — accurate to 0.2 %, replaced anyway
 *   for looking like a magic number;
 * - `max(end_ms) / frames.length` — 237.0 / 225.9 / 212.2 ms, understating the
 *   dwell on all three vendors, because the last committed word is the audio
 *   minus the vendor's finalization lag. See docstring item 4.
 *
 * Only one number here is a duplicate instant: frame 500 is the closing snapshot
 * taken immediately after frame 499's, so a dwell run that reaches the very last
 * frame is over-counted by up to one frame. That errs toward reporting a longer
 * dwell, which is the safe direction for a gate whose job is to catch long
 * dwells, and no measured run in these captures touches the last frame.
 *
 * The writer already computes the true elapsed time per frame and discards it
 * (`observe(started.elapsed())` at `:322`, taken as `|_elapsed|` at `:1083`).
 * Recording it would make every inference above unnecessary. That file belongs
 * to unit E4, so this is a note for E4 and not a change this unit may make.
 */
const CAPTURE_FRAME_MS = 240;

/** Audio a capture covers: the gaps between its frames, not the frames. */
function captureAudioMs(frames: unknown[]): number {
  return Math.max(0, frames.length - 1) * CAPTURE_FRAME_MS;
}

/**
 * The end of the last word the vendor ever committed. **Not a capture length.**
 *
 * Its distance from {@link captureAudioMs} is the vendor's finalization lag, and
 * that is the only thing it is used for — that plus one direction of the cadence
 * guard, since a vendor cannot commit words past the end of the audio, so
 * `max(end_ms)` running beyond the implied audio would mean `CAPTURE_FRAME_MS`
 * is too small.
 */
function lastCommittedWordMs(frames: CapturedRow[][]): number {
  let last = 0;
  for (const frame of frames) {
    for (const row of frame) if (row.end_ms > last) last = row.end_ms;
  }
  return last;
}

/**
 * Observed ms of audio per frame, fitted from the capture.
 *
 * Least squares of the newest committed `end_ms` against frame index, ignoring
 * the first 5 % of frames while the vendor warms up. Over the three committed
 * captures it lands on 240.0 / 239.6 / 240.2 — three vendors converging on the
 * writer's constant, which is what settles the cadence question.
 *
 * **Compared against `CAPTURE_FRAME_MS`, never used as it.** The fit is a
 * property of the vendor's batching as much as of the writer: a vendor that
 * emitted its whole transcript in one burst at the end would fit a slope near
 * zero. Using it as the clock would make the dwell budget depend on how a vendor
 * chooses to batch, which is how the 5 000 ms bar quietly became 5 314 ms.
 */
function fittedFrameMs(frames: CapturedRow[][]): number {
  const newest = frames.map((frame) =>
    frame.reduce((max, row) => (row.end_ms > max ? row.end_ms : max), 0)
  );
  const from = Math.floor(newest.length * 0.05);
  let n = 0;
  let sumX = 0;
  let sumY = 0;
  let sumXX = 0;
  let sumXY = 0;
  for (let index = from; index < newest.length; index++) {
    const y = newest[index] ?? 0;
    n++;
    sumX += index;
    sumY += y;
    sumXX += index * index;
    sumXY += index * y;
  }
  const denominator = n * sumXX - sumX * sumX;
  return denominator === 0 ? 0 : (n * sumXY - sumX * sumY) / denominator;
}

/**
 * The label a row resolves to, derived exactly as the live panes derive it:
 * the name map over the **raw** roster, so a provisional cluster still lands on
 * the shared sentinel, and the numbering order over the **filtered** list, so a
 * provisional id cannot reserve a "Speaker N".
 *
 * `LiveTranscript.tsx:349` puts `useStickySpeakerNumbering` on top of this.
 * Deliberately not reproduced: `stickyNumberingOrder` retains and appends, so
 * the set of ids it yields is always the set of ids it was given, and every
 * question in this file turns on membership rather than position. Threading it
 * per frame would add a moving part that provably cannot change an answer here.
 */
function captionLabelFor(roster: Speaker[]): (speakerId: string | null) => string {
  const nameMap = buildSpeakerNameMap(roster);
  const order = speakerNumberingOrder(roster.filter((speaker) => !speakerIsProvisional(speaker)));
  return (speakerId) => speakerCaptionName(speakerId, nameMap, order);
}

interface DwellReport {
  /** Row-renders that read "Unknown speaker" — zero means nothing to measure. */
  unknownRowFrames: number;
  /** One entry per unknown run, in frames, so the shape can be reported. */
  runs: number[];
  worstFrames: number;
  worstText: string;
  /** Runs that outlived the budget, described for the failure message. */
  stuck: string[];
}

/**
 * How long each row spent reading "Unknown speaker", run by run.
 *
 * Keyed on `sentence.id` — the first segment's id, stable while a row grows.
 * Keying on the text was the first attempt and made the measurement vacuous: a
 * live row's text lengthens every frame, so the dwell clock restarted
 * continually and nothing could ever exceed the budget. It passed, which is
 * exactly how a test that cannot fail announces itself.
 *
 * Reports the whole distribution rather than only the worst row. A single worst
 * case is a pass/fail bit; "one run of 9.1 s" and "forty runs of 6 s" are the
 * same bit and completely different defects, and the owner's report — words
 * staying unknown *"for the rest of the meeting"* — is a claim about the shape.
 */
function measureUnknownDwell(
  frames: CapturedRow[][],
  rowsAt: (frame: CapturedRow[], index: number) => Sentence[],
  labelAt: (index: number) => (speakerId: string | null) => string,
  perFrameMs: number
): DwellReport {
  const unknownSince = new Map<string, number>();
  const runs: number[] = [];
  // Row id → its longest breach, so a row that goes on to 9.1 s is reported at
  // 9.1 s rather than at the 5.0 s frame where it first crossed the budget.
  const breached = new Map<string, { ms: number; text: string }>();
  let unknownRowFrames = 0;
  let worstFrames = 0;
  let worstText = '';

  const close = (id: string, endIndex: number) => {
    const since = unknownSince.get(id);
    if (since === undefined) return;
    runs.push(endIndex - since);
    unknownSince.delete(id);
  };

  for (const [index, frame] of frames.entries()) {
    const label = labelAt(index);
    const seen = new Set<string>();
    for (const sentence of rowsAt(frame, index)) {
      seen.add(sentence.id);
      if (label(sentence.speakerId) !== UNKNOWN_SPEAKER_LABEL) {
        close(sentence.id, index);
        continue;
      }
      unknownRowFrames++;
      const since = unknownSince.get(sentence.id) ?? index;
      unknownSince.set(sentence.id, since);
      const dwell = index - since;
      if (dwell > worstFrames) {
        worstFrames = dwell;
        worstText = sentence.text.slice(0, 60);
      }
      const dwellMs = dwell * perFrameMs;
      if (dwellMs > MAX_UNKNOWN_MS && dwellMs > (breached.get(sentence.id)?.ms ?? 0)) {
        breached.set(sentence.id, { ms: dwellMs, text: sentence.text.slice(0, 48) });
      }
    }
    for (const key of [...unknownSince.keys()]) if (!seen.has(key)) close(key, index);
  }
  // A row still unknown when the capture ends is the worst case, not a case to
  // drop: "stayed unknown to the end" is the owner's exact complaint.
  for (const key of [...unknownSince.keys()]) close(key, frames.length - 1);

  const stuck = [...breached.values()]
    .sort((a, b) => b.ms - a.ms)
    .map((row) => `${row.text} (${Math.round(row.ms)}ms)`);
  return { unknownRowFrames, runs, worstFrames, worstText, stuck };
}

function describeDwell(report: DwellReport, perFrameMs: number): string {
  const sorted = [...report.runs].sort((a, b) => a - b);
  const at = (fraction: number) =>
    Math.round(
      (sorted[Math.min(sorted.length - 1, Math.floor(fraction * sorted.length))] ?? 0) * perFrameMs
    );
  return (
    `runs=${sorted.length} median=${at(0.5)}ms p90=${at(0.9)}ms ` +
    `worst=${report.worstFrames} frames (${Math.round(report.worstFrames * perFrameMs)}ms) ` +
    `unknownRowFrames=${report.unknownRowFrames}`
  );
}

for (const vendor of MEETING_VENDORS) {
  const freshResult = loadMeetingEvidenceCapture<CapturedRow, Speaker>(CAPTURE_DIR, vendor);
  const fresh = freshResult.status === 'verified' ? freshResult.capture : null;
  const frames = fresh?.rows ?? loadMeeting(vendor);
  const speakers = fresh?.speakers ?? loadSpeakers(vendor);
  const speakerFrames = fresh?.speakerFrames ?? loadSpeakerFrames(vendor);
  const freshDwell = evidenceCapability(fresh, 'displayed_unknown_dwell');

  // Announce every gap on stderr. The default reporter prints a skip count and
  // no names, so "10 passed | 2 skipped" read as a clean run for weeks while
  // the D2 gate covered one vendor of three.
  if (!frames) {
    console.warn(
      `[${vendor}] NO CAPTURE: ${vendor}-meeting-rows.json absent — whole suite skipped`
    );
  } else if (!speakerFrames) {
    console.warn(
      `[${vendor}] NO EVIDENCE LANE: ${vendor}-meeting-speaker-frames.json absent — the per-frame "Unknown speaker" dwell is UNMEASURED on this vendor (needs a paid capture run)`
    );
  }
  if (frames && !speakers) {
    console.warn(
      `[${vendor}] NO ROSTER: ${vendor}-meeting-speakers.json absent — folding falls back to the id test, which is narrower than the label test both live surfaces use`
    );
  }
  if (!freshDwell.measurable) {
    console.warn(
      `[${vendor}] FRESH DISPLAYED-UNKNOWN DWELL UNMEASURED: ${freshResult.status === 'unmeasured' ? freshResult.reason : freshDwell.reason}. Legacy fixed-name captures below are diagnostic-only and cannot pass fresh acceptance.`
    );
  }

  describe.skipIf(!freshDwell.measurable)(
    `${vendor}, generation-bound displayed Unknown evidence`,
    () => {
      it('binds every displayed row frame to its same-generation roster frame', () => {
        expect(evidenceCapability(fresh, 'displayed_unknown_dwell').measurable).toBe(true);
      });
    }
  );

  const captureKind = fresh ? 'fresh verified' : 'LEGACY DIAGNOSTIC';
  describe.skipIf(!frames)(`${vendor}, ${captureKind}, meeting caption replay`, () => {
    const captured = () => frames as CapturedRow[][];

    /**
     * The rows a reader sees. The fold predicate is production's, resolved
     * through the same `speakerCaptionName` the rows render with.
     *
     * Without a roster there is nothing to resolve a label against, so the fold
     * degrades to the id test. That is the weaker question this file used to ask
     * everywhere; it survives only as the honest floor for a capture that
     * predates the roster writer, and the warning above names it.
     */
    const render = (rows: CapturedRow[], roster: Speaker[] | null = speakers) => {
      const cache = regroupIncrementally(EMPTY_GROUPING_CACHE, rows.map(toSegment));
      if (!roster) {
        return coalesceTrailingProvisionalTurn(cache.sentences, (speakerId) => speakerId == null);
      }
      const label = captionLabelFor(roster);
      return coalesceTrailingProvisionalTurn(cache.sentences, (speakerId) =>
        isProvisionalRowSpeaker(speakerId, label)
      );
    };

    /**
     * Capability guard for the **clock**, which is a different thing from the
     * guards below for the defect.
     *
     * Every millisecond this file prints is a frame count times
     * `CAPTURE_FRAME_MS`, so if a capture is ever written at another cadence,
     * every duration here is silently wrong by exactly the amount the cadence
     * moved — and the dwell budget moves with it, in whichever direction the new
     * capture happens to push. That has already happened once: a clock taken
     * from the data reported soniox's 9 120 ms dwell as 8 583 ms and turned an
     * unchanged 5 000 ms literal into a 5 314 ms bar. So the capture must agree
     * with the constant before any number derived from it is worth reading.
     */
    it('was written at the cadence this file scales its frames by', () => {
      const fitted = fittedFrameMs(captured());
      const audioMs = captureAudioMs(captured());
      const lastWordMs = lastCommittedWordMs(captured());

      console.info(
        `[${vendor}] cadence: ${captured().length} frames x ${CAPTURE_FRAME_MS}ms = ${audioMs}ms of audio; newest row advances ${fitted.toFixed(1)}ms/frame (fitted); last committed word ${lastWordMs}ms, so this vendor's finalization lag is ${audioMs - lastWordMs}ms — that lag is what an earlier clock mistook for a shorter capture`
      );

      expect(
        Math.abs(fitted - CAPTURE_FRAME_MS) / CAPTURE_FRAME_MS,
        `the newest row advances ${fitted.toFixed(1)}ms per frame, not ${CAPTURE_FRAME_MS}ms. Either the capture writer changed its snapshot cadence (live_vendor_session.rs:317 tick, :321 every 12th chunk) or this vendor batches its finals so hard that a fitted slope means nothing. Either way every duration below is mis-scaled: fix the clock, do not read the numbers`
      ).toBeLessThan(0.05);

      expect(
        audioMs - lastWordMs,
        `the vendor committed words out to ${lastWordMs}ms, past the ${audioMs}ms of audio a ${CAPTURE_FRAME_MS}ms cadence implies, so the cadence is too small and every dwell here is understated`
      ).toBeGreaterThanOrEqual(0);
    });

    it('folds every unattributed fragment into the turn it belongs to', () => {
      const last = captured()[captured().length - 1] ?? [];
      const rawUnattributed = last.filter((row) => !row.speaker_id).length;

      // The capture has to contain the thing being guarded against.
      expect(rawUnattributed, 'no unattributed fragments in this capture to fold').toBeGreaterThan(
        0
      );

      const rows = render(last);
      const unknown = rows.filter((sentence) => sentence.speakerId === null);
      expect(
        unknown.map((sentence) => sentence.text.slice(0, 40)),
        'words reached the screen under no speaker at all'
      ).toEqual([]);
    });

    /**
     * The same question, asked about the label rather than the id — and asked
     * about the *end* of the meeting, which is what it can honestly answer.
     *
     * The test above proves no row is left with a *null* speaker. That is a
     * weaker claim than it reads as, and publishing it as "zero Unknown speaker
     * rows" was wrong: an unpromoted cluster has an id, so it passes that check
     * and still draws "Unknown speaker" on screen. This one resolves every row
     * through the exact function the transcript row uses.
     *
     * It ran as `it.fails` for a while, which was the honest state: the
     * acceptance criterion written down and running against a defect nobody had
     * fixed yet. On the 2026-08-07 captures it failed with six engine clusters
     * for four real people, two of them provisional, drawing "of symbols. You
     * could think of. When" and "at. It's obvious what you're" as Unknown.
     *
     * It passes now because the engine stopped manufacturing those clusters,
     * not because the caption learned to hide them: sub-turns of one
     * segmentation window are grouped by pyannote's own verdict before they are
     * clustered (LUM-0206). Four clusters for four people on all three vendors.
     *
     * **Renamed to say what it measures.** It reads
     * `captured()[captured().length - 1]` against the *final* roster, whose
     * clusters are every one of them promoted by then. That is end-of-meeting
     * knowledge, and an unpromoted cluster is the one thing that cannot exist in
     * it — so a green result here is a statement about the recap surface, not
     * about anything a reader watched happen. The live question is the dwell
     * test below. Kept because "no row is still unknown when the meeting ends"
     * is a real invariant and it is the one LUM-0206 bought.
     */
    it.skipIf(!speakers)(
      'leaves no row reading "Unknown speaker" once the meeting has ended',
      () => {
        const last = captured()[captured().length - 1] ?? [];
        // Same guard as above: a capture with nothing unattributed in it cannot
        // fail this, and would report as proof.
        expect(
          last.filter((row) => !row.speaker_id).length,
          'no unattributed fragments in this capture to resolve'
        ).toBeGreaterThan(0);

        const label = captionLabelFor(speakers as Speaker[]);
        const unknown = render(last)
          .map((sentence) => ({
            label: label(sentence.speakerId),
            text: sentence.text.slice(0, 60),
          }))
          .filter((row) => row.label === UNKNOWN_SPEAKER_LABEL);

        expect(unknown, 'rows that render as Unknown speaker at the end of the meeting').toEqual(
          []
        );
      }
    );

    /**
     * Capability guard for the dwell test that follows.
     *
     * It has to be its own test regardless of what marker that test carries.
     * While it ran as `it.fails`, a guard placed inside it could never fail on
     * its own — `it.fails` reports a **passing** test when its body throws, so
     * a capture that could not express the defect would be indistinguishable
     * from the defect reproducing. That is the fifth variant of the same
     * mistake this run keeps making. The reasoning outlives the marker: now
     * that the test below runs as a plain assertion (see the note at its
     * definition), a capture with no provisional cluster and a dwell test with
     * nothing to report would still look identical from outside this file —
     * "untested" and "no defect" render the same — so the guard stays separate.
     */
    it.skipIf(!speakerFrames)('has a capture that can express an unpromoted speaker', () => {
      const rosters = speakerFrames as Speaker[][];
      const provisionalFrames = rosters.filter((roster) =>
        roster.some(speakerIsProvisional)
      ).length;
      expect(
        provisionalFrames,
        'no frame in this capture carries a provisional cluster, so the dwell test below cannot ' +
          'see the promotion gate at all — and the production fold predicate is indistinguishable ' +
          'from the id test on it'
      ).toBeGreaterThan(0);

      const dwell = measureUnknownDwell(
        captured(),
        (frame, index) => render(frame, rosters[Math.min(index, rosters.length - 1)] ?? []),
        (index) => captionLabelFor(rosters[Math.min(index, rosters.length - 1)] ?? []),
        CAPTURE_FRAME_MS
      );
      expect(
        dwell.unknownRowFrames,
        'no row ever rendered as "Unknown speaker" in this capture'
      ).toBeGreaterThan(0);
    });

    /**
     * The question asked the way a reader lives it: not "was it right at the
     * end?" but "was it ever wrong while I was watching?"
     *
     * Both tests above read the final frame. That is the end of the meeting, and
     * it is not what anybody experiences. The owner's live Soniox session showed
     * three rows reading "Unknown speaker" at 1:43, mid-monologue, on a capture
     * whose last frame scored clean. A gate that only looks at the end cannot
     * see that, and this run has now made the same class of mistake five times:
     * a fixture that could not show a speaker change, a threshold nobody runs, a
     * capture that discarded promotion state, a gate that only reads the last
     * frame, and a guard hidden inside an `it.fails` body.
     *
     * A row being Unknown for a moment is honest — a voice needs about a second
     * before anything can be said about it. Staying Unknown is the defect. So
     * this bounds the dwell: no single row may read "Unknown speaker" for longer
     * than the promotion gate needs, resolved against the roster as it stood AT
     * each frame rather than with end-of-meeting knowledge.
     */
    // No longer `.fails`. One marker on one shared line cannot say "throws for
    // two of these vendors and not the third", and that is now the situation:
    // the body throws for speechmatics and soniox, and does not throw for
    // elevenlabs. Under `.fails` that read exactly backwards — speechmatics and
    // soniox reported **green** over 22 560 ms and 28 080 ms of real words sitting
    // under "Unknown speaker", while elevenlabs reported
    // `Error: Expect test to fail`. Two live defects hidden and one non-defect
    // raised. Removed so each vendor reports its own state.
    //
    // The paragraph that stood here described elevenlabs as passing this line
    // vacuously, on generation `7ac4ad075a7f4451bed1b514a61aa6ba`. That is no
    // longer what happens, and a stale note about a vacuous green is the exact
    // lie it was written to prevent — so it is corrected here rather than left
    // to be read as current. Measured on the newest elevenlabs generation in
    // `.qa-fixtures/live-sequence/`, which is the capture this reads:
    // elevenlabs **throws**, `unknownRowFrames=500`, worst run 84 000 ms on the
    // row "like that. Yeah.". All three vendors now report a real dwell defect
    // on their own numbers.
    //
    // One half of the old note survives and still matters: elevenlabs carries no
    // `provisional` cluster in any frame, so `speakerIsProvisional` never fires
    // and the promotion-gate axis genuinely is unmeasured on this vendor. That
    // is what the capability guard above reports, and it is red for that reason
    // — not because the dwell is unmeasurable. The dwell here is measured, on
    // the null-id lane, and it is red on its own evidence.
    //
    // Do not date these captures by file mtime — the manifest carries no date
    // field. Identify them by generation id.
    //
    // The budget stays at 5 000 ms —
    // `MIN_CONFIRMED_LOCAL_SPEECH_MS`, what the durability gate needs to promote
    // a cluster, and already generous as a thing to read: five seconds of
    // somebody's words under "Unknown speaker" is the complaint, not the
    // tolerance. The first version of this budget was ten seconds, chosen
    // loosely, and the worst case sat inside it, so it passed while the defect
    // it exists to catch was happening. A threshold set where the current
    // behaviour lands is not a standard.
    //
    // The bar is 5 000 ms of **real audio**, measured at the writer's real
    // cadence. At 240 ms per frame a dwell breaches from 21 frames (5 040 ms) —
    // one frame *tighter* than the 22 frames the old `ceil(5000/120000 * 501)`
    // needed, and the plain statement of the budget rather than a ratio.
    //
    // An intermediate version divided the last committed word's time by the frame
    // count, which on soniox is 225.9 ms, moving the first breach to 23 frames
    // and quietly buying 5 314 ms of tolerance while the 5 000 ms literal sat
    // untouched. Restating a bar in units taken from the data is the same move as
    // raising the bar, and it is worse because the literal still reads 5 000.
    it.skipIf(!speakerFrames)('does not leave a row reading "Unknown speaker"', () => {
      const rosters = speakerFrames as Speaker[][];
      const rosterAt = (index: number) => rosters[Math.min(index, rosters.length - 1)] ?? [];
      const dwell = measureUnknownDwell(
        captured(),
        (frame, index) => render(frame, rosterAt(index)),
        (index) => captionLabelFor(rosterAt(index)),
        CAPTURE_FRAME_MS
      );

      console.info(
        `[${vendor}] "Unknown speaker" dwell over ${Math.round(captureAudioMs(captured()) / 1000)}s ` +
          `of audio in ${captured().length} frames (${CAPTURE_FRAME_MS}ms each): ` +
          `${describeDwell(dwell, CAPTURE_FRAME_MS)} — worst row "${dwell.worstText}"`
      );

      expect(dwell.stuck.slice(0, 5), 'rows that stayed "Unknown speaker"').toEqual([]);
    });

    /**
     * The half of the dwell that needs no roster, so it can run on all three
     * vendors instead of the one that has a per-frame capture.
     *
     * `speakerCaptionName` returns the sentinel for a falsy id before it looks
     * at anything else, so a row with no speaker id reads "Unknown speaker"
     * whatever the roster says. That makes this face of the defect derivable
     * from the rows capture alone — and on the refuted D2 evidence it is the
     * *only* source of Unknown row-frames on Speechmatics.
     *
     * Two vendors skip here, and the reason is not a missing fixture. Measured
     * on these captures, soniox and elevenlabs never render a single row with a
     * null speaker id, because `transcript.ts` stamps the open row's speaker
     * onto an unattributed segment before this layer ever sees it. Their
     * unattributed words are not unknown on screen; they are somebody else's.
     * That is D3, not an absence of D2, and the skip message has to say so or
     * it reads as a clean vendor.
     *
     * Two limitations, both conservative, both recorded rather than assumed:
     *
     * - The label goes through production's `speakerCaptionName` with a numbering
     *   order holding every id the capture ever carried, so a null id takes the
     *   `if (!speakerId)` branch and every real id gets a number. It used to
     *   re-implement that branch inline as `speakerId === null ? sentinel :
     *   'named'`, which is faithful today and would keep asserting the old
     *   contract the moment F3 touches `speakerDisplay.ts`. It cannot be
     *   `speakerCaptionName(id, new Map(), [])` — with an empty order *every* id
     *   misses and resolves to the sentinel, which would score every row on
     *   screen as unknown.
     * - The fold still uses `render`'s default (the final roster) while the
     *   question is per-frame. The final roster carries no provisional cluster,
     *   so this fold is *narrower* than production's live fold: it can leave an
     *   unknown row standing that production would have folded away, never hide
     *   one. It over-counts or ties, never under-counts. Soniox has a per-frame
     *   roster that could do better, but then this lane would run on one vendor
     *   instead of three, which is the thing it exists to avoid.
     */
    it('does not leave a row with no speaker at all reading "Unknown speaker"', (ctx) => {
      const everyIdInCapture = [
        ...new Set(
          captured().flatMap((frame) =>
            frame.map((row) => row.speaker_id).filter((id): id is string => id !== null)
          )
        ),
      ];
      const unattributedLabel = (speakerId: string | null) =>
        speakerCaptionName(speakerId, new Map(), everyIdInCapture);
      const dwell = measureUnknownDwell(
        captured(),
        (frame) => render(frame),
        () => unattributedLabel,
        CAPTURE_FRAME_MS
      );

      if (dwell.unknownRowFrames === 0) {
        console.warn(
          `[${vendor}] SKIPPED, cannot express: no rendered row ever carried a null speaker id. The unattributed fragments are not on screen as unknown — they inherited the open row's speaker (transcript.ts), which is D3 rather than a clean result`
        );
        ctx.skip();
        return;
      }

      console.info(
        `[${vendor}] dwell of rows with no speaker at all: ` +
          `${describeDwell(dwell, CAPTURE_FRAME_MS)} — worst row "${dwell.worstText}"`
      );
      expect(
        dwell.stuck.slice(0, 5),
        'rows with no speaker stayed on screen past the promotion budget'
      ).toEqual([]);
    });

    it('never moves a settled row to another line as the meeting runs', () => {
      let previous: { id: string; text: string }[] = [];
      const migrations: string[] = [];
      // What the trailing-row exemption below cannot see, measured so the
      // exemption's cost is a number in this file rather than a footnote.
      let hiddenTruncations = 0;
      let hiddenChars = 0;
      let hiddenInTrailingRow = 0;

      // The live hook retains its cache across frames. A fresh cache per frame
      // measures reload grouping, which cannot recover overwritten legacy keys.
      let liveCache = EMPTY_GROUPING_CACHE;
      const label = speakers ? captionLabelFor(speakers) : null;
      for (const [index, frame] of captured().entries()) {
        liveCache = regroupIncrementally(liveCache, frame.map(toSegment));
        const now = coalesceTrailingProvisionalTurn(liveCache.sentences, (id) =>
          label ? isProvisionalRowSpeaker(id, label) : id === null
        ).map((sentence) => ({ id: sentence.id, text: sentence.text }));

        // Everything but the last row has settled; the last is still in flight.
        //
        // That exemption is why this test reports zero on captures that do
        // contain the defect, and it is kept deliberately: the question here is
        // row *membership* — did the words a reader finished reading move to a
        // different line — and for that, comparing by position is the right
        // question. Whether a single row's own text only ever grew is a
        // different question, keyed on `sentence.id` and with no exemption, and
        // it lives in `captionRowStability.test.ts`. Measured here on these
        // captures, the exemption hides 9 events / 441 chars on speechmatics,
        // 1 / 50 on elevenlabs, 0 on soniox — and every one of the ten sits in
        // the previous frame's trailing row, which is exactly the row this loop
        // skips. Two agents measured that independently and agreed.
        const settled = Math.max(0, Math.min(previous.length, now.length) - 1);
        for (let row = 0; row < settled; row++) {
          if (previous[row]?.text !== now[row]?.text) migrations.push(`frame ${index}, row ${row}`);
        }
        if (now.length < previous.length) {
          migrations.push(`frame ${index}: rows shrank ${previous.length} -> ${now.length}`);
        }

        const byId = new Map(now.map((sentence) => [sentence.id, sentence.text]));
        for (const [row, before] of previous.entries()) {
          const after = byId.get(before.id);
          if (after === undefined || after.startsWith(before.text)) continue;
          hiddenTruncations++;
          hiddenChars += Math.max(0, before.text.length - after.length);
          if (row === previous.length - 1) hiddenInTrailingRow++;
        }
        previous = now;
      }

      if (hiddenTruncations > 0) {
        console.info(
          `[${vendor}] this test's trailing-row exemption hides ${hiddenTruncations} row truncations removing ${hiddenChars} characters a reader had already read (${hiddenInTrailingRow} of them in the previous frame's trailing row) — asserted in captionRowStability.test.ts, not here`
        );
      }
      expect(migrations.slice(0, 5), 'words moved between lines').toEqual([]);
    });
  });
}

describe('cross-vendor paragraph acceptance', () => {
  it.each(CROSS_VENDOR_LIVE_ACCEPTANCE_VENDORS)(
    '%s keeps canonical paragraphs, privacy, export facts and lag capability honest',
    (vendor) => {
      const fixture = createCrossVendorAcceptanceFixture(vendor);
      const score = scoreCrossVendorAcceptance(fixture);

      expect(score.verdict).toBe('pass');
      expect(score.checks.provider_shape.status).toBe('pass');
      expect(score.checks.evidence_contract.status).toBe('pass');
      expect(score.checks.raw_label_privacy.status).toBe('pass');
      expect(score.checks.unknown_boundary.status).toBe('pass');
      expect(score.checks.turn_continuity.status).toBe('pass');
      expect(score.checks.paragraph_projection.status).toBe('pass');
      expect(score.checks.export_recap_parity.status).toBe('pass');
      expect(score.checks.visible_lag_capability.status).toBe('unmeasured');
      expect(score.checks.visible_lag_capability).not.toHaveProperty('numerator');
      expect(score.checks.visible_lag_capability).not.toHaveProperty('denominator');
    }
  );

  it.each(
    CROSS_VENDOR_LIVE_ACCEPTANCE_VENDORS.flatMap(
      (vendor) =>
        [
          [vendor, 'raw_label_leak', 'raw_label_privacy'],
          [vendor, 'unknown_boundary_absorbed', 'unknown_boundary'],
          [vendor, 'continuous_turn_split', 'turn_continuity'],
          [vendor, 'paragraph_projection_split', 'paragraph_projection'],
          [vendor, 'paragraph_projection_name_merge', 'paragraph_projection'],
          [vendor, 'export_recap_divergence', 'export_recap_parity'],
          [vendor, 'lag_missing_as_zero', 'visible_lag_capability'],
          [vendor, 'control_token_only_leak', 'raw_label_privacy'],
          [vendor, 'credential_shaped_public_token', 'raw_label_privacy'],
          [vendor, 'path_shaped_public_token', 'raw_label_privacy'],
          [vendor, 'raw_error_public_token', 'raw_label_privacy'],
          [vendor, 'out_of_grammar_public_token', 'raw_label_privacy'],
          [vendor, 'public_extra_key', 'evidence_contract'],
          [vendor, 'nan_time', 'evidence_contract'],
          [vendor, 'unsafe_integer_time', 'evidence_contract'],
          [vendor, 'negative_time', 'evidence_contract'],
          [vendor, 'reversed_time', 'evidence_contract'],
          [vendor, 'out_of_range_time', 'evidence_contract'],
          [vendor, 'negative_count', 'evidence_contract'],
          [vendor, 'unsafe_count', 'evidence_contract'],
          [vendor, 'out_of_range_count', 'evidence_contract'],
          [vendor, 'unmeasured_lag_has_measurements', 'visible_lag_capability'],
        ] as const
    )
  )('%s rejects %s at %s', (vendor, defect, failedCheck) => {
    const score = scoreCrossVendorAcceptance(
      createCrossVendorAcceptanceFixture(vendor, { defect })
    );

    expect(score.verdict).toBe('fail');
    expect(score.failedChecks).toContain(failedCheck);
  });

  it.each([
    ['speechmatics', 'original_hostile_label_leak_after_source_change'],
    ['soniox', 'original_hostile_label_leak_after_source_change'],
    ['speechmatics', 'bad_speechmatics_shape'],
    ['soniox', 'bad_soniox_shape'],
    ['elevenlabs', 'bad_elevenlabs_shape'],
  ] as const)('%s rejects %s through independent oracle truth', (vendor, defect) => {
    const score = scoreCrossVendorAcceptance(
      createCrossVendorAcceptanceFixture(vendor, { defect })
    );

    expect(score.verdict).toBe('fail');
    expect(score.failedChecks).toContain(
      defect.startsWith('bad_') ? 'provider_shape' : 'raw_label_privacy'
    );
  });

  it.each(
    CROSS_VENDOR_LIVE_ACCEPTANCE_VENDORS.flatMap(
      (vendor) =>
        [
          [vendor, 'stable_reason_control'],
          [vendor, 'stable_reason_raw_error'],
          [vendor, 'visible_lag_reason_control'],
          [vendor, 'visible_lag_reason_raw_error'],
          [vendor, 'schema_reason_control'],
          [vendor, 'schema_reason_raw_error'],
        ] as const
    )
  )('%s rejects content-bearing %s evidence', (vendor, defect) => {
    const score = scoreCrossVendorAcceptance(
      createCrossVendorAcceptanceFixture(vendor, { defect })
    );

    expect(score.verdict).toBe('fail');
    expect(score.failedChecks).toContain(
      defect.startsWith('schema_') ? 'schema_compatibility' : 'evidence_contract'
    );
    expect(score.failedChecks).toContain('raw_label_privacy');
  });
});
