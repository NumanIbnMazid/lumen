import { existsSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import type { Speaker } from '../hooks/useSpeakers.js';
import { buildSpeakerNameMap } from '../hooks/useSpeakers.js';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { EMPTY_GROUPING_CACHE, regroupIncrementally } from './incrementalGrouping.js';
import { UNKNOWN_SPEAKER_LABEL, speakerCaptionName, stableSpeakerOrder } from './speakerDisplay.js';
import { coalesceTrailingProvisionalTurn } from './transcriptTailView.js';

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
 * evidence this run has been bitten by more than once.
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

for (const vendor of ['speechmatics', 'soniox', 'elevenlabs']) {
  const frames = loadMeeting(vendor);
  const speakers = loadSpeakers(vendor);
  const speakerFrames = loadSpeakerFrames(vendor);

  describe.skipIf(!frames)(`${vendor}, a real meeting replayed through the caption path`, () => {
    const captured = () => frames as CapturedRow[][];
    const render = (rows: CapturedRow[]) => {
      const cache = regroupIncrementally(EMPTY_GROUPING_CACHE, rows.map(toSegment));
      return coalesceTrailingProvisionalTurn(cache.sentences, (speakerId) => speakerId == null);
    };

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
     * The reported defect, asked the way the reader experiences it.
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
     */
    it.skipIf(!speakers)('shows no row that a reader would read as "Unknown speaker"', () => {
      const visible = speakers as Speaker[];
      const nameMap = buildSpeakerNameMap(visible);
      const order = stableSpeakerOrder(visible);
      const last = captured()[captured().length - 1] ?? [];

      const unknown = render(last)
        .map((sentence) => ({
          label: speakerCaptionName(sentence.speakerId, nameMap, order),
          text: sentence.text.slice(0, 60),
        }))
        .filter((row) => row.label === UNKNOWN_SPEAKER_LABEL);

      expect(unknown, 'rows that render as Unknown speaker').toEqual([]);
    });

    /**
     * The question asked the way a reader lives it: not "was it right at the
     * end?" but "was it ever wrong while I was watching?"
     *
     * Both tests above read `captured()[captured().length - 1]` — the final
     * frame. That is the end of the meeting, and it is not what anybody
     * experiences. The owner's live Soniox session showed three rows reading
     * "Unknown speaker" at 1:43, mid-monologue, on a capture whose last frame
     * scored clean. A gate that only looks at the end cannot see that, and this
     * run has now made the same class of mistake four times: a fixture that
     * could not show a speaker change, a threshold nobody runs, a capture that
     * discarded promotion state, and a gate that only reads the last frame.
     *
     * A row being Unknown for a moment is honest — a voice needs about a second
     * before anything can be said about it. Staying Unknown is the defect. So
     * this bounds the dwell: no single row may render "Unknown speaker" across
     * more frames than the promotion gate needs, resolved against the roster as
     * it stood AT each frame rather than with end-of-meeting knowledge.
     */
    // `.fails` is the honest state: this is the acceptance criterion, running,
    // against a defect that is not fixed. Measured on the 2026-08-07 Soniox
    // capture, the worst row reads "Unknown speaker" for 38 frames — about 9.1
    // seconds — which is what the owner watched happen live. Fix the promotion
    // path and this starts passing, which turns `.fails` red and forces its
    // removal.
    it.skipIf(!speakerFrames).fails('does not leave a row reading "Unknown speaker"', () => {
      const rosters = speakerFrames as Speaker[][];
      const frames = captured();
      // Frames are polled at a fixed cadence, so a frame count is a duration.
      // Five seconds is what the durability gate needs to promote a cluster
      // (MIN_CONFIRMED_LOCAL_SPEECH_MS), and it is already generous as a thing
      // to read: five seconds of somebody's words under "Unknown speaker" is
      // the complaint, not the tolerance.
      //
      // The first version of this budget was ten seconds, chosen loosely, and
      // the measured worst case is 9.1s — so it passed while the defect it
      // exists to catch was sitting inside it. A threshold set where the
      // current behaviour happens to land is not a standard.
      const MAX_UNKNOWN_FRAMES = Math.ceil((5_000 / 120_000) * frames.length);

      // Keyed on `sentence.id` — the first segment's id, stable while a row
      // grows. Keying on the text was the first attempt and made this test
      // vacuous: a live row's text lengthens every frame, so the dwell clock
      // restarted continually and nothing could ever exceed the budget. It
      // passed, which is exactly how a test that cannot fail announces itself.
      const unknownSince = new Map<string, number>();
      let worstFrames = 0;
      let worstText = '';
      const stuck: string[] = [];
      for (const [index, frame] of frames.entries()) {
        const roster = rosters[Math.min(index, rosters.length - 1)] ?? [];
        const nameMap = buildSpeakerNameMap(roster);
        const order = stableSpeakerOrder(roster);
        const seen = new Set<string>();
        for (const sentence of render(frame)) {
          seen.add(sentence.id);
          const label = speakerCaptionName(sentence.speakerId, nameMap, order);
          if (label !== UNKNOWN_SPEAKER_LABEL) {
            unknownSince.delete(sentence.id);
            continue;
          }
          const since = unknownSince.get(sentence.id) ?? index;
          unknownSince.set(sentence.id, since);
          const dwell = index - since;
          if (dwell > worstFrames) {
            worstFrames = dwell;
            worstText = sentence.text.slice(0, 60);
          }
          if (dwell > MAX_UNKNOWN_FRAMES && !stuck.includes(sentence.id)) {
            stuck.push(`${sentence.text.slice(0, 48)} (${dwell} frames)`);
          }
        }
        for (const key of [...unknownSince.keys()]) {
          if (!seen.has(key)) unknownSince.delete(key);
        }
      }

      const perFrameMs = 120_000 / Math.max(1, frames.length);
      console.info(
        `[${vendor}] longest a row read "Unknown speaker": ${worstFrames} frames ` +
          `(~${Math.round((worstFrames * perFrameMs) / 100) / 10}s) — "${worstText}"`
      );

      expect(stuck.slice(0, 5), 'rows that stayed "Unknown speaker"').toEqual([]);
    });

    it('never moves a settled row to another line as the meeting runs', () => {
      let previous: string[] = [];
      const migrations: string[] = [];
      for (const [index, frame] of captured().entries()) {
        const now = render(frame).map((sentence) => sentence.text);
        const settled = Math.max(0, Math.min(previous.length, now.length) - 1);
        for (let row = 0; row < settled; row++) {
          if (previous[row] !== now[row]) migrations.push(`frame ${index}, row ${row}`);
        }
        if (now.length < previous.length) {
          migrations.push(`frame ${index}: rows shrank ${previous.length} -> ${now.length}`);
        }
        previous = now;
      }
      expect(migrations.slice(0, 5), 'words moved between lines').toEqual([]);
    });
  });
}
