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
     * The reported defect, asked the way the reader experiences it — and it is
     * still failing. `.fails` is deliberate: this is the acceptance criterion
     * for LUM-0206, written down and running, not a lowered bar. Fix the defect
     * and this test starts passing, which turns `.fails` red and forces someone
     * to delete it. That is the point.
     *
     * The test above proves no row is left with a *null* speaker. That is a
     * weaker claim than it reads as, and publishing it as "zero Unknown speaker
     * rows" was wrong: an unpromoted cluster has an id, so it passes that check
     * and still draws "Unknown speaker" on screen.
     *
     * Measured 2026-08-07 on a fresh Speechmatics AMI capture: six engine
     * clusters for four real people, of which A3 and A4 are `provisional` and
     * own rows. Those rows read "Unknown speaker": *"of symbols. You could
     * think of. When"* and *"at. It's obvious what you're"*. That is exactly the
     * report.
     *
     * Note the two are not independent. Fixing this by folding an unpromoted
     * cluster into a neighbour is what production already does, and it can
     * stamp one person's name on another person's words (see the fold's
     * `isProvisionalRowSpeaker` predicate). The rows are a symptom of the
     * engine over-splitting four people into six at the shipped threshold —
     * LUM-0209 — so the honest repair is upstream of the caption.
     */
    it.skipIf(!speakers).fails('shows no row that a reader would read as "Unknown speaker"', () => {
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
