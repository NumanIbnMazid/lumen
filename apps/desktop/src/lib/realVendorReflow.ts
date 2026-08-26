import { existsSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import {
  EMPTY_GROUPING_CACHE,
  type GroupingCache,
  regroupIncrementally,
} from './incrementalGrouping.js';
import {
  type CapturedTranscriptRow,
  capturedRowToTranscriptSegment,
} from './meetingEvidenceCapture.testSupport.js';
import { coalesceTrailingProvisionalTurn } from './transcriptTailView.js';
import { backendTurnKey } from './transcriptTurns.js';

/**
 * LUM-0202, replayed from a real vendor session rather than the simulator.
 *
 * The reported defect — words appearing under an unknown speaker and then
 * jumping to the line above once the speaker resolves — was fixed in three
 * places and verified against the browser simulator. A simulator is not
 * evidence about a vendor.
 *
 * `transcription::live_vendor_session::<vendor>_row_sequence_never_rewrites_a_committed_row`
 * records the row list every **240 ms** of a real paid session and writes it to
 * `.qa-fixtures/live-sequence/<vendor>-rows.json`. Exactly 240: the writer pushes
 * the mixer's 20 ms chunks and snapshots on every twelfth
 * (`live_vendor_session.rs:317`, `:321`). Its own doc comment rounds that to
 * "every ~250 ms" (`:1298`), and reading the rounding as the cadence understates
 * every duration derived from a frame count by 4 %. This suite asserts on row
 * membership and never converts frames to milliseconds, so nothing here depends
 * on it — `meetingCaptionQuality.test.ts` does, and it carries the constant and a
 * guard that the capture matches it. This replays that sequence
 * through the grouping path the live surfaces actually use and asks the only
 * question that matters: did any words move between lines?
 *
 * One suite per vendor, because the three commit on unrelated rules —
 * Speechmatics settles a final about 2 s behind the audio, Soniox about 6 s,
 * ElevenLabs only on a detected pause — so identical audio produces three
 * different row sequences and the caption path meets a different problem in
 * each. A clean Speechmatics replay says nothing about the other two.
 *
 * The captures are paid runs, so they are not committed. Without one a vendor's
 * suite skips rather than passing quietly — a green result from a file that does
 * not exist would be exactly the false evidence this work has been bitten by
 * repeatedly.
 */

type CapturedRow = CapturedTranscriptRow;

// Resolved from this file, not the working directory: vitest runs from
// apps/desktop and the captures live at the repository root.
const captureFor = (vendor: string) =>
  resolve(
    dirname(fileURLToPath(import.meta.url)),
    `../../../../.qa-fixtures/live-sequence/${vendor}-rows.json`
  );

function loadCapture(vendor: string): CapturedRow[][] | null {
  const path = captureFor(vendor);
  if (!existsSync(path)) return null;
  try {
    const frames = JSON.parse(readFileSync(path, 'utf8')) as CapturedRow[][];
    return Array.isArray(frames) && frames.length > 0 ? frames : null;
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

describe('real vendor reflow capture turn membership', () => {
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

/** The rows a reader sees: grouped, then coalesced as closely as this capture allows. */
function rendered(cache: GroupingCache) {
  // **Not the production predicate, and the difference is not cosmetic.** Both
  // live surfaces fold with `isProvisionalRowSpeaker`, which resolves the row's
  // *label* and so also folds a row whose cluster the engine never promoted
  // (`LiveTranscript.tsx:366`, `LiveTranscriptPartialLayer.tsx:139`). The id
  // test below is strictly narrower.
  //
  // It stays because there is nothing here to resolve a label against: the
  // capture writer for `<vendor>-rows.json` records rows only, and no
  // `<vendor>-speakers.json` sits beside it. `meetingCaptionQuality.test.ts`
  // uses the production predicate because the meeting captures do carry a
  // roster. Recorded rather than silently accepted, because "the same predicate
  // the layer uses" is what the previous comment claimed and it was not true.
  return coalesceTrailingProvisionalTurn(cache.sentences, (speakerId) => speakerId == null);
}

/**
 * Declare the replay suite for one vendor. Skips entirely when that vendor's
 * capture is absent, which is the normal state of a clean checkout.
 */
// biome-ignore lint/suspicious/noExportsInTest: the tiny vendor declaration files import this shared suite.
export function describeVendorReflow(vendor: string): void {
  const frames = loadCapture(vendor);

  describe.skipIf(!frames)(`a real ${vendor} session, replayed through the caption path`, () => {
    it("never moves a settled row's words to another line", () => {
      const captured = frames as CapturedRow[][];
      let cache = EMPTY_GROUPING_CACHE;
      let previous: { id: string; text: string }[] = [];
      const migrations: string[] = [];
      let speakerChanges = 0;
      let lastSpeakers = new Map<string, string | null>();
      // Rows that were EVER visible without a speaker: their later resolution
      // is exactly what the capture must contain (LUM-0234).
      const everUnattributed = new Set<string>();
      // What the trailing-row exemption below cannot see, counted so its cost is
      // a number this file prints rather than a footnote somebody has to find.
      let hiddenTruncations = 0;
      let hiddenChars = 0;
      let hiddenInTrailingRow = 0;

      for (const [index, frame] of captured.entries()) {
        for (const row of frame) {
          if (row.speaker_id == null) everUnattributed.add(row.id);
          if (lastSpeakers.has(row.id) && lastSpeakers.get(row.id) !== row.speaker_id) {
            speakerChanges++;
          }
        }
        lastSpeakers = new Map(frame.map((row) => [row.id, row.speaker_id]));

        cache = regroupIncrementally(cache, frame.map(toSegment));
        const now = rendered(cache).map((sentence) => ({ id: sentence.id, text: sentence.text }));

        // Everything but the last row has settled; the last is still in flight.
        //
        // The exemption is kept, and it is why this test can report zero on a
        // capture that does contain a defect. The question here is row
        // *membership* — did words a reader finished reading move to a different
        // line — and comparing by position is the right question for that. Row
        // *text* stability is a different question, keyed on `sentence.id` with
        // no exemption, and `captionRowStability.test.ts` owns it. Measured on
        // the committed `speechmatics-rows.json`: this loop reports 0
        // migrations while 3 truncations removing 114 characters happen, all
        // three in the previous frame's trailing row — the row it skips.
        const settled = Math.max(0, Math.min(previous.length, now.length) - 1);
        for (let row = 0; row < settled; row++) {
          if (previous[row]?.text !== now[row]?.text) {
            migrations.push(
              `frame ${index}, row ${row}: "${(previous[row]?.text ?? '').slice(0, 50)}" -> "${(now[row]?.text ?? '').slice(0, 50)}"`
            );
          }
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

      // The capture has to contain the event that causes the defect, or a clean
      // result says nothing at all. One exemption is honest (LUM-0234): a
      // vendor whose every row arrives with its speaker already resolved has
      // nothing pending, so nothing could jump — a loud pass, not an
      // unmeasurable, and the word-migration assertion below still runs over
      // the settled rows. It stays a failure when any row was ever visible
      // unattributed, because then the capture should contain its resolution.
      if (speakerChanges === 0 && everUnattributed.size === 0) {
        console.info(
          `[${vendor}] no late attribution occurred, and none was needed: every row was drawn with its speaker already resolved (LUM-0234)`
        );
      } else {
        expect(speakerChanges, `no speaker ever resolved in the ${vendor} capture`).toBeGreaterThan(
          0
        );
      }
      expect(captured.length).toBeGreaterThan(10);
      expect(migrations.slice(0, 5), `words moved between lines on ${vendor}`).toEqual([]);
    });

    it('loses no words from first frame to last', () => {
      const captured = frames as CapturedRow[][];
      const last = captured[captured.length - 1] ?? [];
      let cache = EMPTY_GROUPING_CACHE;
      for (const frame of captured) cache = regroupIncrementally(cache, frame.map(toSegment));

      const renderedText = rendered(cache)
        .map((s) => s.text)
        .join(' ');
      for (const row of last) {
        const words = row.text.trim();
        if (words.length < 4) continue;
        expect(
          renderedText,
          `a committed ${vendor} row is missing from the rendered transcript: "${words.slice(0, 40)}"`
        ).toContain(words);
      }
    });
  });
}
