import { existsSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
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
  MEETING_VENDORS,
  capturedRowToTranscriptSegment,
  evidenceCapability,
  loadMeetingEvidenceCapture,
} from './meetingEvidenceCapture.testSupport.js';
import {
  isProvisionalRowSpeaker,
  speakerCaptionName,
  stableSpeakerOrder,
} from './speakerDisplay.js';
import { type Sentence, markSpeakerContinuations } from './transcript.js';
import { segmentsEqual } from './transcriptCursor.js';
import { coalesceTrailingProvisionalTurn } from './transcriptTailView.js';
import { backendTurnKey } from './transcriptTurns.js';

/**
 * D3 and D4, scored against the AMI manual words layer: does a rendered row hold
 * one person's words, does it print that person's name, and does a short
 * interjection get a row of its own?
 *
 * Nothing in this repository asked those questions. `meetingCaptionQuality.test.ts`
 * loads no ground truth at all — it asks "is any row's speaker id null?" and "does
 * any row read Unknown speaker?", both of which a row confidently carrying the
 * wrong person's cluster passes. `scripts/speaker-harness.sh` scores the acoustic
 * timeline as time spans, and DER never sees a row.
 *
 * ## The metric, and the one that was rejected
 *
 * Truth words are credited to a **vendor final** by word midpoint inside that
 * final's own span, and the final's majority truth speaker is the one owning most
 * of them. A row's speaker is then the majority over its member finals.
 *
 * The obvious alternative — credit a row with every truth word whose midpoint
 * falls inside the *row's* span — was measured and thrown away. The AMI ES2004a
 * 720–840 s window holds 21.0 s of genuinely concurrent truth turns, so scoring
 * the ground-truth turns *themselves* under it gives 15 of 36 "contaminated" and
 * 19.1 % of words "in the wrong row" — worse than any vendor. A gate on that
 * metric is unsatisfiable by construction, and every reduction in it can be bought
 * by shortening rows instead of attributing them correctly.
 *
 * ## No expected numbers are written down here
 *
 * Three honest implementations of the per-final metric disagreed on this exact
 * fixture: 8/3/4 impure rows, then 8/0/2, then the 7/2/3 this file prints. A
 * fourth measurement disagreed about the intra-final count too (3/10/8 finals
 * here against 2/9/7 measured beside it). Each assertion therefore states the
 * invariant and prints what it measured; the baseline is whatever the run
 * reports, recorded outside the test. Pinning any of those numbers as an
 * expected value would encode a scorer's rounding as a product contract.
 *
 * ## Why all three assertions, not just the first
 *
 * Forcing an unattributed final onto its own row makes the row pure while still
 * stamping the previous speaker's id on it — `transcript.ts:215-217` sets
 * `rowSpeakerId = continuesTurn ? openSpeakerId : speakerId` and `continuesTurn`
 * is true whenever `speakerId === null`. Measured directly: breaking at the
 * unattributed segment turns `[D "Long stretch by D. Yeah. The main"]` into
 * `[D "Long stretch by D."] [D "Yeah. The main"]` — a pure row with the wrong
 * name on it. A purity-only gate would go green on that change while the caption
 * still prints somebody else's name, so the label assertion exists to stop it.
 *
 * And the recall assertion is split in two because a vendor can simply not
 * transcribe the interrupting speaker: ElevenLabs rendered `"Yeah."` for a
 * stretch where D spoke eleven words, and produced nothing at all for A's 2.9 s
 * turn. Row construction cannot recover words that never arrived, and optimising
 * row boundaries for them would waste the work.
 *
 * The captures are paid vendor runs. A vendor with no capture, or with a capture
 * that cannot express the defect, skips loudly here rather than passing quietly —
 * four green publications in this run came from evidence that could not express
 * what it was certifying.
 */

/**
 * Nothing this file reads is in the repository.
 *
 * `.qa-fixtures/` is gitignored (`.gitignore:78`) and `git ls-files .qa-fixtures`
 * is empty. The capture writer says so itself — "Ignored by git — it is evidence
 * for one run, not a committed fixture" (`live_vendor_session.rs:1187-1188`).
 * An earlier draft of this file called these inputs *committed* in three places,
 * which made the gate a permanent red on any clean checkout: red for a reason no
 * change to this repository could ever fix, which teaches a reader to ignore
 * reds. So an absent input skips loudly below, naming the path and the command
 * that rebuilds it.
 *
 * Committing them is deliberately not this file's decision. What may enter git
 * is governed by `docs/project/testing/labelled-audio-fixture-registry.md`: the
 * truth layer is a licensed-corpus derivative, and each capture is a paid vendor
 * session.
 */
const FIXTURE_DIR = resolve(dirname(fileURLToPath(import.meta.url)), '../../../../.qa-fixtures');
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

const CAPTURE_DIR = capturesFrom(resolve(FIXTURE_DIR, 'live-sequence'));
const TRUTH_PATH = resolve(FIXTURE_DIR, 'generated/ami-es2004a.word-truth.json');
const rowsPath = (vendor: string) =>
  resolve(FIXTURE_DIR, `live-sequence/${vendor}-meeting-rows.json`);
const speakersPath = (vendor: string) =>
  resolve(FIXTURE_DIR, `live-sequence/${vendor}-meeting-speakers.json`);

/** Free and deterministic: the AMI words layer, from the manual annotations. */
const REBUILD_TRUTH =
  'node scripts/transcription-qa/build-ami-speaker-truth.mjs ' +
  '--words .qa-fixtures/corpora/ami-annotations/words --out .qa-fixtures/generated ' +
  '--meeting ES2004a';

/**
 * One vendor's meeting capture. **This spends money** — a real session on the
 * AMI slice, per invocation — and the leg panics rather than skipping if either
 * switch is missing, on purpose (`live_vendor_session.rs:57`).
 */
const rebuildCapture = (vendor: string) =>
  [
    `LUMEN_${vendor.toUpperCase()}_API_KEY=… cargo test`,
    `--config 'env.LUMEN_LIVE_VENDOR_LEGS="1"'`,
    '--manifest-path apps/desktop/src-tauri/Cargo.toml --bins',
    `${vendor}_meeting_attribution_of_turn_openings`,
    '-- --ignored --nocapture --test-threads=1',
  ].join(' ');

/**
 * The replay window `scripts/speaker-harness.sh:168` cuts, in seconds.
 *
 * 120 s is the length of the replayed *audio*, not of any capture: the last
 * final ends at 118.72 s (speechmatics), 113.16 s (soniox) and 106.32 s
 * (elevenlabs), so 58 of the 434 windowed truth words sit past the shortest
 * capture's tail. That is safe here and must not be "fixed" by shortening the
 * window — a truth word with no covering final is simply excluded from ASR
 * recall, and therefore from every assertion. E6 item 5 is being repaired for
 * the mirror-image mistake, a hardcoded 120 s span asserted over a 113.16 s
 * capture; do not re-derive that lesson backwards from this constant.
 */
const WINDOW_START_SEC = 720;
const WINDOW_LENGTH_SEC = 120;

/**
 * Silence that ends a truth turn, matching the generated turn layer's own rule
 * (`scripts/transcription-qa/build-ami-speaker-truth.mjs:267`, `--max-gap` default
 * 0.5 s). Turns are re-derived here from the words layer rather than read from
 * `ami-es2004a.turn-truth.json` so the whole gate rests on one artefact, and so
 * the windowing happens before the merge instead of after it.
 */
const TURN_GAP_MS = 500;

/** An interjection, as acceptance criterion 4 defines it: a 1–3 s turn. */
const INTERJECTION_MIN_MS = 1_000;
const INTERJECTION_MAX_MS = 3_000;

/**
 * One truth word in a row that belongs to somebody else is boundary rounding —
 * AMI word times and vendor final times are two different clocks agreeing to
 * about a word. Two is a fragment.
 */
const MIN_MINORITY_WORDS = 2;

type CapturedRow = CapturedTranscriptRow;

/** `{speaker, start, end}` in seconds, absolute in the full 1049 s meeting. */
interface TruthWord {
  speaker: string;
  start: number;
  end: number;
}

interface Span {
  speaker: string;
  startMs: number;
  endMs: number;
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

const loadFrames = (vendor: string) => loadJson<CapturedRow[][]>(rowsPath(vendor));

const loadSpeakers = (vendor: string) => loadJson<Speaker[]>(speakersPath(vendor));

/**
 * The full meeting's words, cut to the replayed window and rebased to it.
 *
 * `ami-es2004a.word-truth.json` holds all 2614 words of ES2004a, 0.37–1049.04 s.
 * It is gitignored like everything else under `.qa-fixtures/`, but unlike the
 * captures it is free to rebuild (`REBUILD_TRUTH`) from the licensed annotations.
 * The 720–840 s window the captures replay is derived here by subtraction, so no
 * second truth artefact and no extra build step are needed.
 */
function windowedTruthWords(): Span[] {
  const words = loadJson<TruthWord[]>(TRUTH_PATH);
  if (!words) return [];
  const startMs = WINDOW_START_SEC * 1_000;
  const endMs = startMs + WINDOW_LENGTH_SEC * 1_000;
  const out: Span[] = [];
  for (const word of words) {
    const wordStart = Math.round(word.start * 1_000);
    const wordEnd = Math.round(word.end * 1_000);
    const middle = (wordStart + wordEnd) / 2;
    if (middle < startMs || middle >= endMs) continue;
    out.push({ speaker: word.speaker, startMs: wordStart - startMs, endMs: wordEnd - startMs });
  }
  return out.sort((a, b) => a.startMs - b.startMs || a.endMs - b.endMs);
}

/** Consecutive words of one speaker, merged across gaps under `TURN_GAP_MS`. */
function truthTurns(words: Span[]): Span[] {
  const bySpeaker = new Map<string, Span[]>();
  for (const word of words) {
    const list = bySpeaker.get(word.speaker);
    if (list) list.push(word);
    else bySpeaker.set(word.speaker, [word]);
  }
  const turns: Span[] = [];
  for (const [speaker, list] of bySpeaker) {
    let current: Span | null = null;
    for (const word of [...list].sort((a, b) => a.startMs - b.startMs || a.endMs - b.endMs)) {
      if (current && word.startMs - current.endMs < TURN_GAP_MS) {
        current.endMs = Math.max(current.endMs, word.endMs);
        continue;
      }
      current = { speaker, startMs: word.startMs, endMs: word.endMs };
      turns.push(current);
    }
  }
  return turns.sort(
    (a, b) => a.startMs - b.startMs || a.endMs - b.endMs || a.speaker.localeCompare(b.speaker)
  );
}

/**
 * Truth turns in `[minMs, maxMs]` whose neighbours are somebody else.
 *
 * "Neighbour" is the turn immediately before and after in start order. AMI turns
 * genuinely overlap, so that ordering is a convention rather than a fact about
 * the room; it is the same convention the acceptance criterion uses when it says
 * "a speaker other than the current one".
 */
function interjections(turns: Span[], minMs: number, maxMs: number): Span[] {
  return turns.filter((turn, index) => {
    const length = turn.endMs - turn.startMs;
    if (length < minMs || length > maxMs) return false;
    const before = turns[index - 1];
    const after = turns[index + 1];
    if (!before || !after) return false;
    return before.speaker !== turn.speaker && after.speaker !== turn.speaker;
  });
}

const overlaps = (a: { startMs: number; endMs: number }, b: { startMs: number; endMs: number }) =>
  a.startMs < b.endMs && b.startMs < a.endMs;

/** Milliseconds as seconds, for reports a human reads next to the AMI annotations. */
const sec = (ms: number, digits = 1) => (ms / 1_000).toFixed(digits);

/** Truth words per speaker whose midpoint falls inside `[startMs, endMs]`. */
function truthWordsIn(words: Span[], startMs: number, endMs: number): Map<string, number> {
  const counts = new Map<string, number>();
  for (const word of words) {
    const middle = (word.startMs + word.endMs) / 2;
    if (middle < startMs || middle > endMs) continue;
    counts.set(word.speaker, (counts.get(word.speaker) ?? 0) + 1);
  }
  return counts;
}

/** Argmax, ties broken by speaker name so a rerun cannot report a different winner. */
function majority(counts: Map<string, number>): string | null {
  let best: string | null = null;
  let bestCount = 0;
  for (const [speaker, count] of [...counts.entries()].sort(([a], [b]) => a.localeCompare(b))) {
    if (count > bestCount) {
      best = speaker;
      bestCount = count;
    }
  }
  return best;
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

describe('meeting truth capture turn membership', () => {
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
 * Hand the grouper back the same object for a row this frame did not change.
 *
 * `regroupIncrementally` finds its resume point by reference equality
 * (`incrementalGrouping.ts:41`) and the store deliberately keeps the previous
 * object for every unchanged row (`useTranscript.ts:349-366`, LUM-0191). Mapping
 * each frame to fresh objects — which `realVendorReflow.ts:113` and
 * `meetingCaptionQuality.test.ts:116` both do — makes `common` zero at every
 * frame, so `establishedBreaks` carries *every* known break instead of only the
 * ones inside the rebuilt region. That is strictly more break-stickiness than
 * production has, which means strictly more rows, which understates a row-purity
 * defect. Measured both ways on these captures: the impure-row counts are
 * identical, but the interned path is the one that ships.
 *
 * The same helper sits in `captionRowStability.test.ts`. Neither file may reach
 * into the other in this wave — one unit owns one file — so it is duplicated
 * rather than shared, deliberately and temporarily.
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
 * The fold production runs, not a reduction of it.
 *
 * `LiveTranscript.tsx:366` and `LiveTranscriptPartialLayer.tsx:139` fold with
 * `isProvisionalRowSpeaker` resolved through `speakerCaptionName`, so an
 * unpromoted cluster — which carries a perfectly ordinary id — folds too. The
 * existing meeting gate folds with `(speakerId) => speakerId == null`
 * (`meetingCaptionQuality.test.ts:117`), a different predicate over the same
 * rows; repairing that file is E6's job, not this one's.
 */
function productionFold(roster: Speaker[]): (sentences: Sentence[]) => Sentence[] {
  const nameMap = buildSpeakerNameMap(roster);
  const order = stableSpeakerOrder(roster);
  return (sentences) =>
    coalesceTrailingProvisionalTurn(sentences, (speakerId) =>
      isProvisionalRowSpeaker(speakerId, (id) => speakerCaptionName(id, nameMap, order))
    );
}

/**
 * Which vendor finals ended up in which rendered row.
 *
 * `Sentence` carries no member list, so the mapping is reconstructed: grouping
 * hands back `firstSegmentIndex`, a partition of the segment array, and the fold
 * only ever passes a row through, relabels it, or space-joins a consecutive run
 * into one row. Walking both lists and accumulating until the text matches
 * exactly recovers the partition — and throws rather than guessing if it ever
 * stops matching, because a silently wrong membership map would make every number
 * below meaningless.
 */
function rowMembership(
  preFold: Sentence[],
  firstSegmentIndex: number[],
  segmentCount: number,
  folded: Sentence[]
): number[][] {
  const preFoldMembers = firstSegmentIndex.map((from, index) => {
    const to = firstSegmentIndex[index + 1] ?? segmentCount;
    return Array.from({ length: Math.max(0, to - from) }, (_, offset) => from + offset);
  });
  if (folded === preFold) return preFoldMembers;

  const out: number[][] = [];
  let source = 0;
  for (const row of folded) {
    if (source >= preFold.length) {
      throw new Error('the caption fold returned more rows than grouping produced');
    }
    let text = preFold[source]?.text ?? '';
    const members = [...(preFoldMembers[source] ?? [])];
    source++;
    while (text !== row.text && source < preFold.length) {
      const nextText = preFold[source]?.text ?? '';
      text = text && nextText ? `${text} ${nextText}` : text || nextText;
      members.push(...(preFoldMembers[source] ?? []));
      source++;
    }
    if (text !== row.text) {
      throw new Error(`could not map a folded row back to its finals: ${row.text.slice(0, 60)}`);
    }
    out.push(members);
  }
  return out;
}

interface ScoredFinal {
  startMs: number;
  endMs: number;
  text: string;
  speakerId: string | null;
  /** Majority truth speaker over the words inside this final's own span. */
  truth: string | null;
  /** How many of those words are the majority speaker's. */
  words: number;
  /**
   * How many are somebody else's — words this final holds and the row metric
   * throws away. Measured, printed, never asserted; see the purity test.
   */
  minorityWords: number;
}

interface ScoredRow {
  row: Sentence;
  finals: ScoredFinal[];
  /** Truth words per speaker, credited through the finals this row holds. */
  words: Map<string, number>;
  truth: string | null;
  label: string;
}

interface Scored {
  rows: ScoredRow[];
  /** Majority truth speaker per cluster id, over every final carrying it. */
  clusterTruth: Map<string, string | null>;
  scoredFinals: number;
}

/** Replay every frame, then score the settled last frame against truth. */
function score(frames: CapturedRow[][], roster: Speaker[], words: Span[]): Scored {
  const fold = productionFold(roster);
  const intern = makeSegmentInterner();
  // Persistent across frames, as the live surface keeps it
  // (`useIncrementalGroupedSentences.ts:22`). A fresh cache would discard
  // `establishedBreaks` and score a path nothing ships.
  let cache = EMPTY_GROUPING_CACHE;
  for (const frame of frames) cache = regroupIncrementally(cache, intern(frame));

  const segments = cache.segments;
  const folded = fold(cache.sentences);
  const membership = rowMembership(
    cache.sentences,
    cache.firstSegmentIndex,
    segments.length,
    folded
  );

  const nameMap = buildSpeakerNameMap(roster);
  const order = stableSpeakerOrder(roster);
  const clusterWords = new Map<string, Map<string, number>>();
  const rows: ScoredRow[] = [];
  let scoredFinals = 0;

  for (const [index, row] of folded.entries()) {
    const finals: ScoredFinal[] = [];
    const rowWords = new Map<string, number>();
    for (const segmentIndex of membership[index] ?? []) {
      const segment = segments[segmentIndex];
      // Grouping skips empty finals, so they belong to no row on screen.
      if (!segment || !segment.text.trim()) continue;
      const startMs = Number(segment.start_ms ?? 0);
      const endMs = Number(segment.end_ms ?? startMs);
      const counts = truthWordsIn(words, startMs, endMs);
      const truth = majority(counts);
      const speakerId = segment.speaker_id ?? null;
      const owned = truth ? (counts.get(truth) ?? 0) : 0;
      const inFinal = [...counts.values()].reduce((sum, count) => sum + count, 0);
      finals.push({
        startMs,
        endMs,
        text: segment.text.trim(),
        speakerId,
        truth,
        words: owned,
        minorityWords: inFinal - owned,
      });
      if (!truth) continue;
      scoredFinals++;
      rowWords.set(truth, (rowWords.get(truth) ?? 0) + owned);
      if (!speakerId) continue;
      const cluster = clusterWords.get(speakerId) ?? new Map<string, number>();
      cluster.set(truth, (cluster.get(truth) ?? 0) + owned);
      clusterWords.set(speakerId, cluster);
    }
    rows.push({
      row,
      finals,
      words: rowWords,
      truth: majority(rowWords),
      label: speakerCaptionName(row.speakerId, nameMap, order),
    });
  }

  const clusterTruth = new Map<string, string | null>();
  for (const [cluster, counts] of clusterWords) clusterTruth.set(cluster, majority(counts));
  return { rows, clusterTruth, scoredFinals };
}

interface MonologueSpan {
  /** The one truth speaker holding the floor for the whole span. */
  truth: string;
  startMs: number;
  endMs: number;
  /** The rendered rows the span is made of, in reading order. */
  rows: ScoredRow[];
  /** This span's first row's position in `scored.rows`, for the chain walk below. */
  firstRowIndex: number;
  /**
   * How many of those rows print a *named* re-assertion of the span's own
   * speaker. DECISION 2 (owner, 2026-08-22) — see the comment inside
   * `monologueSpans` for what this used to count and why that was wrong.
   */
  headers: number;
  /** Rows in the span carrying a speaker id at all, whether or not they re-head. */
  namedRows: number;
  /**
   * Rows in the span carrying no speaker id — an honest interruption. Never a
   * header, never folded into `headers`, always reported on its own line.
   */
  unattributedInterruptions: number;
}

/**
 * Consecutive rendered rows that are one person talking without stopping.
 *
 * This is the instrument nothing in this repository had. `meetingCaptionQuality`
 * counts rows and names; the purity gate above asks whether one row holds two
 * people. Neither asks the opposite question — whether one person's continuous
 * speech was rendered as several turns — which is why LUM-0207 shipped twice and
 * why commit 4d4aed6 split a sentence with every existing gate green.
 *
 * A span extends across the row boundary only when both halves are the same
 * truth speaker *and* the acoustic gap between them is under `TURN_GAP_MS`, the
 * same 0.5 s silence the truth turn layer itself breaks on. A pause longer than
 * that is a real turn boundary in the room, and printing the name again after
 * one is not a defect — so those breaks start a new span rather than being
 * counted against the caption.
 *
 * Rows with no truth speaker (nothing in the AMI words layer overlaps them) end
 * the current span and belong to none: crediting them either way would be a
 * statement about a stretch that was never scored.
 */
function monologueSpans(scored: Scored): MonologueSpan[] {
  // Corrected 2026-08-21 (independent review): this used to claim production
  // renders `continuesSpeaker` and that is what suppresses a repeated header.
  // It does not. Every surface renders committed rows through
  // `projectTranscriptParagraphs`, which cuts a new paragraph — and prints a
  // fresh header — on any change in `canonicalSpeakerOwnerKey` alone; it never
  // reads `continuesSpeaker`. `TranscriptSentenceRowInner`, the one component
  // that does honour the flag, has rendered on no production path since
  // commit `1b7678c7` ("render semantic paragraphs on every surface"). So this gate
  // scores a real, tested rule — the same rule `LiveTranscript.tsx` and
  // `LiveTranscriptPartialLayer.tsx` compute via `markSpeakerContinuations` —
  // but that rule is not yet consulted by what a reader actually sees. See
  // LUM-0192's 2026-08-21 entries.
  //
  // DECISION 2 (owner, 2026-08-22; `.plumbline/runs/20260819-vendor-
  // diarization-and-transcript-readability/findings/{display-grouping,
  // reviewer-display-grouping}.md`).
  //
  // What the OLD rule measured: every row where `!row.continuesSpeaker`,
  // named or not. `continuesCanonicalSpeaker` (`transcript.ts`) always
  // returns false for an unnamed row ("an unattributed row never continues
  // anybody"), so an honestly-unattributed interruption was *always*
  // `!continuesSpeaker` and was *always* counted — one named speaker's header
  // plus N separate "Unknown speaker" interjections scored `1 + N`, which the
  // LUM-0230 preference (never name an unattributed row) makes impossible to
  // ever bring green by any honest display rule.
  //
  // What the NEW rule measures: only a NAMED re-assertion of the span's own
  // speaker counts as a repeated header. An unattributed row inside the span
  // is real information — kept on its own count (`unattributedInterruptions`),
  // reported always, never hidden and never folded into `headers`.
  //
  // This also closes the zero-headers blind spot independent review found (a
  // literal `span.headers === 0` — e.g. soniox 10500-14940ms: two rows, the
  // same raw cluster, the first bridging in from before the span, so neither
  // one ever re-heads it): `namedRows` is tracked alongside `headers` so the
  // caller can tell "no named row ever appeared here" (`namedRows === 0`, out
  // of this rule's scope) from "a named row appeared but never got its own
  // header" (`namedRows > 0` and `headers === 0`) — the second is strictly
  // worse than the reprint this gate exists to catch, and is asserted on
  // separately where this function is called.
  const marked = markSpeakerContinuations(scored.rows.map((row) => row.row));
  const spans: MonologueSpan[] = [];
  let current: MonologueSpan | null = null;
  for (const [index, scoredRow] of scored.rows.entries()) {
    const row = marked[index];
    const previous = marked[index - 1];
    const truth = scoredRow.truth;
    if (!row || !truth) {
      current = null;
      continue;
    }
    const continues =
      current !== null &&
      previous !== undefined &&
      scored.rows[index - 1]?.truth === truth &&
      row.startMs - previous.endMs < TURN_GAP_MS;
    if (!continues || current === null) {
      current = {
        truth,
        startMs: row.startMs,
        endMs: row.endMs,
        rows: [],
        firstRowIndex: index,
        headers: 0,
        namedRows: 0,
        unattributedInterruptions: 0,
      };
      spans.push(current);
    }
    const span = current;
    span.endMs = Math.max(span.endMs, row.endMs);
    span.rows.push(scoredRow);
    if (row.speakerId) {
      span.namedRows++;
      if (!row.continuesSpeaker) span.headers++;
    } else {
      span.unattributedInterruptions++;
    }
  }
  return spans;
}

/**
 * Whether a genuine header for this row's own speaker exists anywhere in its
 * unbroken continuation chain, walking backward from `index` through the full
 * `marked` row sequence — not just this row's own `MonologueSpan`.
 *
 * DECISION 2, follow-up ruling (owner, 2026-08-22). The zero-headers check
 * below first fired per-span, which caught more than the reviewer's own
 * shape: a span whose first row bridges in from the *previous span* — a
 * scorer-only boundary, drawn on truth continuity, that a reader never sees —
 * is not "nobody's name is ever printed"; the reader saw it at the top of the
 * paragraph this row is still, visibly, part of. Walking the chain instead of
 * the span answers the question a reader actually experiences: is there a
 * header anywhere in the unbroken run of rows this one continues from?
 *
 * An unattributed row is skipped (it carries no header information either
 * way, same as `monologueSpans`'s own count); a row with `continuesSpeaker
 * === false` is the chain's origin and ends the walk.
 *
 * ## Why this should read as an invariant, not a live defect-finder
 *
 * Walking back from *any* named row's continuation chain will always reach a
 * row with `continuesSpeaker === false` eventually, given how
 * `stepSpeakerContinuation` (`transcript.ts`) is built today: the first time
 * a raw speaker id is ever named, nothing has been established yet for it to
 * continue, so that occurrence cannot itself be a continuation. A named row
 * whose chain has no header anywhere would mean `stepSpeakerContinuation`
 * itself has a hole — `lastNamedSpeakerId` not tracked correctly, or a
 * continuation flag set with no matching origin — which is exactly the class
 * of regression worth a standing check, even though it is not expected to
 * fire while that function stays correct. This is why the follow-up ruling
 * that added this walk expected the zero-header failures on today's captures
 * to drop to "only genuinely nameless chains (possibly zero)" rather than
 * promising a specific nonzero count.
 */
function chainHasHeader(marked: Sentence[], index: number): boolean {
  for (let i = index; i >= 0; i--) {
    const row = marked[i];
    if (!row?.speakerId) continue;
    if (!row.continuesSpeaker) return true;
  }
  return false;
}

/** Speakers other than the row's own majority contributing at least two words. */
function minorityIn(row: ScoredRow): { speaker: string; words: number }[] {
  return [...row.words.entries()]
    .filter(([speaker, count]) => speaker !== row.truth && count >= MIN_MINORITY_WORDS)
    .map(([speaker, count]) => ({ speaker, words: count }))
    .sort((a, b) => b.words - a.words || a.speaker.localeCompare(b.speaker));
}

/**
 * How many more truth words the row's own majority holds than the engine's
 * label does, credited through this row's own finals only.
 *
 * DECISION 1 (owner, 2026-08-22; trace: `.plumbline/runs/
 * 20260819-vendor-diarization-and-transcript-readability/findings/
 * mislabel-trace.md`). `classifyMislabelled` below floors a row's *majority*
 * the same way this file already floors its *minorities* (`MIN_MINORITY_WORDS`
 * above): a margin under that floor is boundary rounding between two clocks
 * (AMI word times, vendor final times), not an attribution error, because a
 * 1:1 midpoint tie inside one vendor final can fall either way depending only
 * on `majority()`'s alphabetical tie-break.
 */
function mislabelMargin(row: ScoredRow, clusterTruth: Map<string, string | null>): number {
  const engineTruth = row.row.speakerId ? (clusterTruth.get(row.row.speakerId) ?? null) : null;
  const majorityWords = row.truth ? (row.words.get(row.truth) ?? 0) : 0;
  const engineWords = engineTruth ? (row.words.get(engineTruth) ?? 0) : 0;
  return majorityWords - engineWords;
}

/**
 * Named rows split into a genuine mislabel and a merely vendor-mixed row.
 *
 * A row "disagrees" when its own truth majority differs from what the
 * engine's cluster is mostly named for. Traced against a fresh capture
 * (mislabel-trace.md), 4 of 5 disagreeing rows on Speechmatics/ElevenLabs were
 * not an engine defect at all: the vendor sent one final whose span straddles
 * two people's words, the row's credited majority is a 1:1 tie, and the
 * engine's label is already correct for the words it was actually handed — a
 * row is indivisible below a vendor final (LUM-0223's concluded floor), so
 * nothing downstream can split it. Only a disagreement whose margin clears
 * `MIN_MINORITY_WORDS` is `mislabelled`; the rest is `vendorMixed` — printed
 * always, asserted on never, so a tie is never mistaken for silence.
 */
function classifyMislabelled(
  named: ScoredRow[],
  clusterTruth: Map<string, string | null>
): { mislabelled: ScoredRow[]; vendorMixed: ScoredRow[] } {
  const engineTruth = (row: ScoredRow) =>
    row.row.speakerId ? (clusterTruth.get(row.row.speakerId) ?? null) : null;
  const disagreeing = named.filter((row) => engineTruth(row) !== row.truth);
  return {
    mislabelled: disagreeing.filter(
      (row) => mislabelMargin(row, clusterTruth) >= MIN_MINORITY_WORDS
    ),
    vendorMixed: disagreeing.filter(
      (row) => mislabelMargin(row, clusterTruth) < MIN_MINORITY_WORDS
    ),
  };
}

/**
 * How long a row may run and still count as *this interjection's* row.
 *
 * Without a bound, any row whose majority truth speaker happens to be the
 * interjector scores as separating them, however long it is: a 23 s row that is
 * mostly A's other speech and happens to span A's 2.9 s aside is not the aside
 * getting a row of its own, and crediting it would let a report claim a
 * separation a reader never saw.
 *
 * The numbers are a shape rule, not a measurement. Twice the turn, because a
 * separated row is allowed to be sloppy at both ends but not to be a different
 * utterance; plus one second flat, because a vendor final routinely opens before
 * the first word and closes after the last, and a 1 s turn cannot be held by a
 * row capped at 2 s. Do not tune either to move a number.
 */
const OWN_ROW_SPAN_FACTOR = 2;
const OWN_ROW_SPAN_SLACK_MS = 1_000;

interface Recall {
  total: number;
  /** Interjections with any vendor final overlapping them at all. */
  anyText: number;
  /** Interjections where an overlapping final is mostly the interjector's words. */
  asr: number;
  /** Of those, ones given a row of their own, distinct from both neighbours. */
  row: number;
  /** Of those rows, how many carry no speaker id — a row, but an unnamed one. */
  rowUnnamed: number;
  missed: string[];
  /** The unnamed ones, spelled out, because they are asserted separately. */
  unnamed: string[];
}

/**
 * Two numbers, deliberately, because they have different owners.
 *
 * ASR recall is the vendor's: with no word-level vendor timings in these
 * captures, "did the vendor transcribe this interjection" is approximated as "is
 * there a final overlapping it whose own majority truth speaker is the
 * interjector". That is the honest reading of the fixture — a long final full of
 * the *other* speaker's words overlapping the interjection is not the
 * interjection being transcribed, and counting it as one is how ElevenLabs's
 * missing 2.9 s turn would have looked recalled.
 *
 * Row recall is ours: of the interjections whose words did arrive, how many got a
 * row of their own, no longer than `OWN_ROW_SPAN_FACTOR` allows, carrying a
 * different speaker from the rows either side. A row with no speaker id counts
 * toward the number — it is not the neighbour's row and does not print the
 * neighbour's name — and is *also* collected in `unnamed`, which the test
 * asserts empty. An unnamed row is D2's defect; earlier this file said it "must
 * not be laundered through D4's number" while only counting it, and the label
 * assertion cannot catch it either, because that one filters unnamed rows out
 * before it looks for a wrong name.
 */
function interjectionRecall(scored: Scored, targets: Span[]): Recall {
  const finals = scored.rows.flatMap((row) => row.finals);
  let anyText = 0;
  let asr = 0;
  let row = 0;
  let rowUnnamed = 0;
  const missed: string[] = [];
  const unnamed: string[] = [];

  for (const turn of targets) {
    const at = `${turn.speaker} ${sec(turn.startMs, 2)}-${sec(turn.endMs, 2)}s`;
    const covering = finals.filter((final) => overlaps(final, turn));
    if (covering.length > 0) anyText++;
    if (!covering.some((final) => final.truth === turn.speaker)) continue;
    asr++;

    const budgetMs = (turn.endMs - turn.startMs) * OWN_ROW_SPAN_FACTOR + OWN_ROW_SPAN_SLACK_MS;
    const separating = scored.rows.filter((candidate, index) => {
      if (candidate.truth !== turn.speaker) return false;
      if (!overlaps({ startMs: candidate.row.startMs, endMs: candidate.row.endMs }, turn)) {
        return false;
      }
      const before = scored.rows[index - 1];
      const after = scored.rows[index + 1];
      const differs = (neighbour: ScoredRow | undefined) =>
        !neighbour || neighbour.row.speakerId !== candidate.row.speakerId;
      return differs(before) && differs(after);
    });
    const own = separating.find(
      (candidate) => candidate.row.endMs - candidate.row.startMs <= budgetMs
    );
    if (!own) {
      const absorbed = scored.rows.find((candidate) =>
        overlaps({ startMs: candidate.row.startMs, endMs: candidate.row.endMs }, turn)
      );
      const overlong = separating[0];
      const why = overlong
        ? [
            `(a row whose majority is ${turn.speaker} does span it, but it runs`,
            `${sec(overlong.row.endMs - overlong.row.startMs)}s against the`,
            `${sec(budgetMs)}s this turn may claim, so it is that speaker's other`,
            'talk, not this aside)',
          ].join(' ')
        : '';
      missed.push(
        [
          `${at} absorbed into a row whose majority is ${absorbed?.truth ?? 'nobody'}`,
          `labelled "${absorbed?.label ?? 'no row'}"`,
          why,
        ]
          .filter(Boolean)
          .join(' ')
      );
      continue;
    }
    row++;
    if (!own.row.speakerId) {
      rowUnnamed++;
      unnamed.push(`${at} got a row of its own, and that row carries no speaker id`);
    }
  }
  return { total: targets.length, anyText, asr, row, rowUnnamed, missed, unnamed };
}

const VENDORS = MEETING_VENDORS;

const TRUTH_WORDS = windowedTruthWords();
const TRUTH_TURNS = truthTurns(TRUTH_WORDS);
const INTERJECTIONS = interjections(TRUTH_TURNS, INTERJECTION_MIN_MS, INTERJECTION_MAX_MS);
/** The 0.3–3.0 s band, reported for scale only — never asserted on. */
const SHORT_TURNS = interjections(TRUTH_TURNS, 300, INTERJECTION_MAX_MS);

/**
 * Which inputs are absent here, each with the command that rebuilds it.
 *
 * A test that cannot see its fixture must say which file and how to get it. The
 * distinction between "no file" and "a file that holds nothing useful" is kept,
 * because the second is a corrupt rebuild and the first is just a fresh clone.
 */
function missingInputs(): string[] {
  const out: string[] = [];
  if (!existsSync(TRUTH_PATH)) {
    out.push(`${TRUTH_PATH}\n      rebuild (free): ${REBUILD_TRUTH}`);
  } else if (TRUTH_WORDS.length === 0) {
    out.push(
      `${TRUTH_PATH} exists but holds no word inside ` +
        `${WINDOW_START_SEC}-${WINDOW_START_SEC + WINDOW_LENGTH_SEC} s` +
        `\n      rebuild (free): ${REBUILD_TRUTH}`
    );
  }
  for (const vendor of VENDORS) {
    const gone = [rowsPath(vendor), speakersPath(vendor)].filter((path) => !existsSync(path));
    if (gone.length > 0) {
      out.push(`${gone.join('\n    ')}\n      rebuild (COSTS MONEY): ${rebuildCapture(vendor)}`);
    }
  }
  return out;
}

const MISSING = missingInputs();

if (MISSING.length > 0) {
  console.warn(
    [
      'D3/D4: these inputs are absent here, and `.qa-fixtures/` is gitignored so absent is the',
      'normal state on a fresh clone. Everything that needs one SKIPPED below — nothing passed.',
      `\n    ${MISSING.join('\n    ')}`,
    ].join(' ')
  );
}

/** Which vendors could be scored at all, for the suite-level guard at the end. */
const legacyCapability = new Map<string, number>();
const freshD4Capability = new Map<string, number>();

for (const vendor of VENDORS) {
  const freshResult = loadMeetingEvidenceCapture<CapturedRow, Speaker>(CAPTURE_DIR, vendor);
  const fresh = freshResult.status === 'verified' ? freshResult.capture : null;
  const frames = fresh?.rows ?? loadFrames(vendor);
  const roster = fresh?.speakers ?? loadSpeakers(vendor);
  const ready = !!frames && !!roster && TRUTH_WORDS.length > 0;
  const stableMembership = evidenceCapability(fresh, 'stable_turn_membership');
  let freshD4Recall: Recall | null = null;
  if (ready) legacyCapability.set(vendor, (frames as CapturedRow[][]).length);
  if (fresh && TRUTH_WORDS.length > 0 && stableMembership.measurable) {
    freshD4Recall = interjectionRecall(
      score(fresh.rows, fresh.speakers, TRUTH_WORDS),
      INTERJECTIONS
    );
    if (freshD4Recall.asr > 0) freshD4Capability.set(vendor, freshD4Recall.asr);
  }
  if (!fresh) {
    console.warn(
      `[${vendor}] FRESH D3/D4 UNMEASURED: ${freshResult.status === 'unmeasured' ? freshResult.reason : 'capture unavailable'}. Legacy fixed-name rows remain diagnostic-only and cannot pass fresh truth acceptance.`
    );
  }
  if (!ready) {
    console.warn(
      [
        `[${vendor}] D3/D4 NOT MEASURED: SKIPPED, not passed. Missing`,
        !frames || !roster ? `${rowsPath(vendor)} or ${speakersPath(vendor)}` : TRUTH_PATH,
        '— see the rebuild command above.',
      ].join(' ')
    );
  }

  const captureKind = fresh ? 'fresh verified' : 'LEGACY DIAGNOSTIC';
  describe.skipIf(!ready)(`${vendor}, ${captureKind}, AMI row truth`, () => {
    // Scored once. Replaying 501 frames and counting truth words per final is the
    // expensive part, and all three assertions ask about the same rendering.
    let scored: Scored;

    const rendering = () => {
      scored ??= score(frames as CapturedRow[][], roster as Speaker[], TRUTH_WORDS);
      return scored;
    };

    /**
     * The last frame, and only the last frame.
     *
     * It is the settled state — every late attribution has landed and every heal
     * has run — so it is the reading most favourable to the code. A row mixing
     * two people *there* is not a transient. Whether a row was wrong while the
     * reader was watching it is a different question and it has its own gate
     * (`captionRowStability.test.ts`).
     *
     * ## What a green here does and does not say
     *
     * It says: no row holds two finals whose majority truth speakers differ. It
     * does **not** say the acceptance criterion's words, "zero rows contain
     * segments belonging to two different ground-truth speakers", because a
     * single vendor final can itself straddle a handoff and carry both people's
     * words. That contamination is inside one segment the vendor sent us, and no
     * row boundary can undo it, so it is reported beside the assertion and never
     * asserted on — a gate on it would be unsatisfiable by any correct change,
     * which is the trap the row-span metric fell into above.
     *
     * The number is worth watching all the same: the run that first measured it
     * found finals holding two or more of somebody else's words on every vendor,
     * so a green row-purity number arriving with that count unchanged means the
     * words are still mixed, one layer down.
     */
    it('never renders a row mixing finals attributed to two different people', () => {
      const { rows, scoredFinals } = rendering();
      const contaminatable = rows.filter(
        (row) => row.finals.filter((final) => final.truth).length >= 2
      ).length;

      // The capture has to contain rows that could be impure, or a clean result
      // is a statement about the fixture and not about the caption path.
      expect(
        scoredFinals,
        `no ${vendor} final overlaps a truth word, so nothing here can be scored`
      ).toBeGreaterThan(0);
      expect(
        contaminatable,
        `every ${vendor} row holds at most one scoreable final, so no row can be impure`
      ).toBeGreaterThan(0);

      const impure = rows.filter((row) => minorityIn(row).length > 0);
      const scored = rows.flatMap((row) => row.finals).filter((final) => final.truth);
      const insideFinals = scored.reduce((sum, final) => sum + final.minorityWords, 0);
      console.info(
        `[${vendor}] rows=${rows.length} contaminatable=${contaminatable} ` +
          `impureRows=${impure.length} scoredFinals=${scoredFinals} ` +
          `crossSpeakerFinals=${rows.reduce(
            (sum, row) =>
              sum + row.finals.filter((final) => final.truth && final.truth !== row.truth).length,
            0
          )}`
      );
      // The layer below the assertion: words the vendor put inside one final
      // that belong to somebody else, which the row metric discards. Reported so
      // a green above is never reported as acceptance criterion 3.
      console.info(
        `[${vendor}] insideFinals: minorityWords=${insideFinals} ` +
          `majorityWords=${scored.reduce((sum, final) => sum + final.words, 0)} ` +
          `finalsWithAnyMinority=${scored.filter((final) => final.minorityWords > 0).length} ` +
          `finalsWith${MIN_MINORITY_WORDS}OrMore=${
            scored.filter((final) => final.minorityWords >= MIN_MINORITY_WORDS).length
          } (the vendor's mixing, not ours — never asserted)`
      );
      for (const row of impure.slice(0, 3)) {
        const alien = row.finals
          .filter((final) => final.truth && final.truth !== row.truth)
          .slice(0, 4)
          .map(
            (final) =>
              `    ${final.truth} ${sec(final.startMs, 2)}-${sec(final.endMs, 2)}s ` +
              `id=${final.speakerId?.slice(0, 8) ?? 'NULL'} ${JSON.stringify(final.text.slice(0, 40))}`
          );
        console.info(
          `[${vendor}] row ${sec(row.row.startMs)}-${sec(row.row.endMs)}s ` +
            `majority=${row.truth} label="${row.label}" ` +
            `minority=${JSON.stringify(minorityIn(row))}\n${alien.join('\n')}`
        );
      }

      expect(
        impure.slice(0, 5).map(
          (row) =>
            `${sec(row.row.startMs)}-${sec(row.row.endMs)}s ` +
            `majority=${row.truth} minority=${minorityIn(row)
              .map((entry) => `${entry.speaker}:${entry.words}`)
              .join(',')}`
        ),
        'rows mixing finals attributed to two different people'
      ).toEqual([]);
    }, 180_000);

    /**
     * The assertion that stops a purity fix from shipping a fake green.
     *
     * A row's rendered name comes from its `speakerId`, and a cluster is only as
     * good as the person it mostly belongs to. So the cluster's own majority
     * truth speaker is what the row's name *says*, and it has to agree with what
     * the row's words *are*.
     */
    it("never prints one person's name on another person's row", () => {
      const { rows, clusterTruth } = rendering();

      // A capture whose every row is unattributed cannot express a wrong name.
      const named = rows.filter((row) => row.row.speakerId && row.truth);
      expect(
        named.length,
        `no ${vendor} row carries both a speaker id and scoreable words`
      ).toBeGreaterThan(0);

      // DECISION 1 (owner, 2026-08-22; `.plumbline/runs/20260819-vendor-
      // diarization-and-transcript-readability/findings/mislabel-trace.md`).
      //
      // What the OLD rule measured: any row whose truth majority differed at
      // all from its cluster's overall truth majority — a bare `!==`. Why
      // that was not the defect: traced against a fresh capture, 4 of 5 rows
      // it flagged on Speechmatics/ElevenLabs were a single vendor final
      // straddling two people's words, credited to the row as a 1:1 midpoint
      // tie that `majority()`'s alphabetical tie-break (line ~318) resolves
      // to whichever name sorts first — the opposite of whoever the vendor
      // actually transcribed in three of those four cases, and the only name
      // available in the fourth. A row cannot be split below a vendor final
      // (LUM-0223's concluded floor), and the engine's label was already
      // correct for the words it was handed, so scoring it as a mislabel
      // punished boundary rounding this file already discounts for
      // minorities (`MIN_MINORITY_WORDS`) but had never applied to a row's
      // own majority.
      //
      // What the NEW rule measures: the identical floor, applied to the
      // margin by which the row's majority beats the engine label's own
      // truth-word count inside this row. A tie (margin 0) or a one-word
      // margin no longer trips this assertion — but is never swallowed
      // silently; both are printed, always, on the `vendor-mixed rows` line
      // below, so a reader can still audit every case the floor declined to
      // call a mislabel. Red-proofed against the one genuine engine error the
      // trace found (speechmatics 35.4-37.5s, margin 6 in these captures) —
      // see `findings/scorer-semantics.md` for the replay against that exact
      // capture from the 2026-08-21 morning run, confirming it still trips.
      const oldRuleMislabelled = named.filter(
        (row) =>
          (row.row.speakerId ? (clusterTruth.get(row.row.speakerId) ?? null) : null) !== row.truth
      );
      const { mislabelled, vendorMixed } = classifyMislabelled(named, clusterTruth);

      console.info(
        `[${vendor}] namedRows=${named.length} ` +
          `mislabelledRows=${mislabelled.length} (old rule counted ${oldRuleMislabelled.length}) ` +
          `vendorMixedRows=${vendorMixed.length} ` +
          `unnamedRows=${rows.filter((row) => !row.row.speakerId).length} ` +
          `clusters=${[...clusterTruth.entries()]
            .map(([id, truth]) => `${id.slice(0, 8)}->${truth}`)
            .join(' ')}`
      );

      // Always printed, never hidden: every disagreeing row the floor
      // declined to call a mislabel, because its margin over the engine
      // label's own truth-word count inside this row is a tie or one word —
      // a vendor final straddling a handoff, not an attribution error.
      const vendorMixedLine =
        vendorMixed.length === 0
          ? 'none'
          : vendorMixed
              .map(
                (row) =>
                  `${sec(row.row.startMs)}-${sec(row.row.endMs)}s words are ${row.truth} ` +
                  `(margin ${mislabelMargin(row, clusterTruth)}), renders "${row.label}" ` +
                  `(cluster ${(row.row.speakerId as string).slice(0, 8)} is mostly ` +
                  `${clusterTruth.get(row.row.speakerId as string)})`
              )
              .join(' | ');
      console.info(
        `[${vendor}] vendor-mixed rows (tie or 1-word margin, not counted as mislabelled): ${vendorMixedLine}`
      );

      expect(
        mislabelled.map(
          (row) =>
            `${sec(row.row.startMs)}-${sec(row.row.endMs)}s ` +
            `words are ${row.truth} (margin ${mislabelMargin(row, clusterTruth)} over the label), ` +
            `renders "${row.label}" (cluster ${(row.row.speakerId as string).slice(0, 8)} is mostly ` +
            `${clusterTruth.get(row.row.speakerId as string)})`
        ),
        "rows printing one person's name over another person's words, by a margin no boundary rounding explains"
      ).toEqual([]);
    }, 180_000);

    /**
     * Recall over the ground-truth interjections, as two numbers.
     *
     * If the vendor transcribed none of them this test skips rather than
     * comparing 0 with 0 — that equality is exactly the vacuous green this run
     * has already published four times.
     */
    it('gives every interjection it heard a row of its own', (ctx) => {
      const scoring = rendering();

      // Without a short truth turn between two other speakers there is no D4 to
      // find, whatever the caption does.
      expect(
        INTERJECTIONS.length,
        'the AMI window holds no 1-3 s turn between two other speakers'
      ).toBeGreaterThan(0);

      const recall = interjectionRecall(scoring, INTERJECTIONS);
      const wide = interjectionRecall(scoring, SHORT_TURNS);
      console.info(
        `[${vendor}] interjections 1-3s: total=${recall.total} ` +
          `overlappedByAnyText=${recall.anyText} asrRecall=${recall.asr}/${recall.total} ` +
          `rowRecall=${recall.row}/${recall.asr} (of which unnamed rows: ${recall.rowUnnamed})\n` +
          `[${vendor}] same, 0.3-3.0s band for scale: total=${wide.total} ` +
          `asrRecall=${wide.asr} rowRecall=${wide.row}/${wide.asr} unnamed=${wide.rowUnnamed}`
      );
      for (const line of recall.missed) console.info(`[${vendor}]   ${line}`);
      for (const line of recall.unnamed) console.info(`[${vendor}]   ${line}`);

      if (recall.asr === 0) {
        console.warn(
          [
            `[${vendor}] D4 ROW RECALL NOT MEASURED: ${vendor} transcribed none of the`,
            `${recall.total} truth interjections.`,
            `${recall.anyText} of them are overlapped only by another speaker's final,`,
            'which is not the same thing. No row rule can recover words that never',
            `arrived, so ${vendor} SKIPPED, not passed.`,
          ].join(' ')
        );
        ctx.skip();
        return;
      }

      expect(
        recall.missed,
        `interjections the ${vendor} transcript contains but no row separates`
      ).toEqual([]);

      // Separating an interjection into a row that says nothing about who spoke
      // is D2's defect wearing D4's clothes. Necessarily empty while row recall
      // is 0, so this is a trap set for the fix rather than a live measurement —
      // and the fix is exactly the change that creates unnamed rows.
      expect(
        recall.unnamed,
        `interjections ${vendor} separated into a row with no speaker id — a row, not an attribution`
      ).toEqual([]);
    }, 180_000);

    /**
     * D2, and the gate this repository never had.
     *
     * The audit's RC4 finding, stated plainly: no test here counts rows against
     * one person's *continuous* speech, so commit 4d4aed6 shipped a change that
     * cut a sentence in half with every existing gate green. Row purity cannot
     * see it — two rows that each hold nothing but A's words are both perfectly
     * pure and together are one sentence torn apart. The name gate cannot see it
     * either — both halves can carry the right name.
     *
     * `markSpeakerContinuations` (`transcript.ts`) exists so that a monologue
     * broken into several rows prints its owner's name once; the break is
     * allowed, the repeat is not, because a name repeated mid-sentence reads
     * as a second turn (LUM-0207). That is the invariant asserted here, over
     * real vendor captures, for the first time — but see the note on "what a
     * green here proves" below before reading it as a statement about what a
     * reader sees.
     *
     * ## What is asserted, and what is only watched
     *
     * Asserted: at most one header inside one continuous same-speaker stretch.
     * Watched and printed, never asserted: rows per span. A monologue legitimately
     * breaks into several rows — an unbroken one is the wall of text LUM-0203 was
     * about — and every one of these captures does it, so a gate on the count
     * would be unsatisfiable by any correct change. The count is the number that
     * moves when a ledger change starts minting extra turns, which is what 4d4aed6
     * did, so it is recorded on every run.
     *
     * ## The one exclusion, and why it is not a loophole
     *
     * A span holding a row attributed to a *different named* cluster is left out.
     * That row re-prints a header because it says somebody else spoke, which is
     * the defect the name gate above already owns; counting it twice would make
     * this gate a second, blurrier copy of that one. Spans whose only variation
     * is an *unattributed* row stay in scope on purpose — that is exactly
     * 4d4aed6's shape, one person's speech split at the seam where attribution
     * had not landed yet, and excluding it would let the regression back through.
     * The excluded spans are printed, not hidden.
     *
     * ## Identity map
     *
     * Production passes `speakerContinuationMap` so two ids that are one person
     * count as a continuation. Nothing here does, which can only ever count *more*
     * headers, never fewer.
     *
     * ## What a green here proves, and what it does not (added 2026-08-21)
     *
     * `markSpeakerContinuations` is real, tested, and bounded to the backend's
     * own envelope for this inference (`BRIDGE_ADJACENCY_GAP_MS`,
     * `BRIDGE_MAX_UNATTRIBUTED_RUN_MS` in `transcript.ts`) — but no production
     * surface currently reads the flag it computes. `LiveTranscript.tsx` and
     * `LiveTranscriptPartialLayer.tsx` both call it, and both then render
     * through `projectTranscriptParagraphs`, which decides the reader-visible
     * header count from `canonicalSpeakerOwnerKey` alone and never consults
     * `continuesSpeaker`. `TranscriptSentenceRowInner`, the one component that
     * does honour it, has rendered on no production path since commit `1b7678c7`
     * ("render semantic paragraphs on every surface"). So a green here is a
     * green in *this scorer* and in the live tail's own internal state, not
     * yet in what a reader reads — that is the paragraph-lane follow-up LUM-0192
     * records.
     */
    it('prints one speaker header per continuous same-speaker turn', () => {
      const scoring = rendering();
      const spans = monologueSpans(scoring);

      // A capture with no continuous stretch rendered as several rows cannot
      // express D2 at all, and a green over it would be a fact about the fixture.
      const multiRow = spans.filter((span) => span.rows.length > 1);
      expect(
        multiRow.length,
        `no ${vendor} monologue is rendered as more than one row, so nothing here can be split`
      ).toBeGreaterThan(0);

      const otherName = (span: MonologueSpan) => {
        const named = span.rows.map((row) => row.row.speakerId).filter((id): id is string => !!id);
        return new Set(named).size > 1;
      };
      const contested = spans.filter(otherName);
      const inScope = spans.filter((span) => !otherName(span));

      const rowsPerSpan = spans.map((span) => span.rows.length);
      // Old-rule number kept printable (DECISION 2): the OLD `headers` counted
      // every non-continuing row, named or not — exactly `headers` plus the
      // `unattributedInterruptions` this new rule now tracks apart from it.
      const oldRuleHeaders = spans.map((span) => span.headers + span.unattributedInterruptions);
      console.info(
        `[${vendor}] turnContinuity spans=${spans.length} multiRowSpans=${multiRow.length} ` +
          `rowsPerSpan max=${Math.max(...rowsPerSpan)} ` +
          `mean=${(rowsPerSpan.reduce((sum, n) => sum + n, 0) / spans.length).toFixed(2)} ` +
          `distribution=${JSON.stringify(
            rowsPerSpan.reduce<Record<number, number>>((acc, n) => {
              acc[n] = (acc[n] ?? 0) + 1;
              return acc;
            }, {})
          )} ` +
          `totalHeaders=${spans.reduce((sum, span) => sum + span.headers, 0)} ` +
          `(old rule totalled ${oldRuleHeaders.reduce((sum, n) => sum + n, 0)}) ` +
          `totalUnattributedInterruptions=${spans.reduce(
            (sum, span) => sum + span.unattributedInterruptions,
            0
          )} ` +
          `spansWithARowNamedForSomebodyElse=${contested.length} (excluded, the name gate owns those)`
      );
      for (const span of contested) {
        console.info(
          `[${vendor}]   excluded ${sec(span.startMs)}-${sec(span.endMs)}s truth=${span.truth} ` +
            `labels=${span.rows.map((row) => row.label).join('|')}`
        );
      }

      // Always printed, never hidden (DECISION 2): every in-scope span that
      // holds an honestly-unattributed row, which the old rule folded
      // silently into `headers` instead of reporting on its own.
      const withInterruptions = inScope.filter((span) => span.unattributedInterruptions > 0);
      const unattributedLine =
        withInterruptions.length === 0
          ? 'none'
          : withInterruptions
              .map(
                (span) =>
                  `${sec(span.startMs)}-${sec(span.endMs)}s ${span.truth} ` +
                  `(${span.unattributedInterruptions} unattributed of ${span.rows.length} rows)`
              )
              .join(' | ');
      console.info(`[${vendor}] unattributed interruptions inside the span: ${unattributedLine}`);

      expect(
        inScope
          .filter((span) => span.headers > 1)
          .map((span) => {
            const read = span.rows
              .map((row) => `"${row.label}" ${JSON.stringify(row.row.text.slice(0, 30))}`)
              .join(' / ');
            return (
              `${sec(span.startMs)}-${sec(span.endMs)}s ${span.truth} talking without stopping, ` +
              `${span.rows.length} rows, ${span.headers} headers: ${read}`
            );
          }),
        'one person talking without stopping, rendered with their name printed more than once'
      ).toEqual([]);

      // DECISION 2's second half: the zero-headers blind spot independent
      // review found (LUM-0192 2026-08-21, "finding 6"), read at chain level
      // per the follow-up ruling (owner, 2026-08-22). `namedRows > 0` means
      // the span does have an identifiable speaker; `headers === 0` means
      // every named row in *this span* rendered as a continuation of
      // something established before it started. That is not, by itself,
      // "nobody's name is ever printed" — a span whose first row continues
      // across a bounded, honest gap from the same speaker's earlier span is
      // exactly the joined paragraph chain markSpeakerContinuations is
      // supposed to produce, and the reader sees the name at its top. So this
      // only fails once `chainHasHeader` confirms the name is missing not
      // just from this span, but from the whole unbroken chain of rows this
      // span's first row continues from — one person's continuous speech
      // rendered with nobody's name anywhere in it is worse than a reprint,
      // and that failure is real regardless of which scorer-side span
      // boundary it happens to fall on.
      const marked = markSpeakerContinuations(scoring.rows.map((row) => row.row));
      expect(
        inScope
          .filter(
            (span) =>
              span.namedRows > 0 &&
              span.headers === 0 &&
              !chainHasHeader(marked, span.firstRowIndex)
          )
          .map((span) => {
            const read = span.rows
              .map((row) => `"${row.label}" ${JSON.stringify(row.row.text.slice(0, 30))}`)
              .join(' / ');
            return (
              `${sec(span.startMs)}-${sec(span.endMs)}s ${span.truth} talking without stopping, ` +
              `${span.rows.length} rows, 0 headers, and no header anywhere in the chain it continues ` +
              `from: ${read}`
            );
          }),
        "one person's continuous speech rendered with nobody's name anywhere in its chain"
      ).toEqual([]);
    }, 180_000);
  });

  describe.skipIf(!fresh || TRUTH_WORDS.length === 0)(
    `${vendor}, fresh generation-bound D4 acceptance`,
    () => {
      it('owns every ASR-recalled 1-3 s interjection in its own row', (ctx) => {
        if (!stableMembership.measurable) {
          console.warn(
            `[${vendor}] FRESH D4 ROW OWNERSHIP UNMEASURED: ${stableMembership.reason}. SKIPPED, not passed.`
          );
          ctx.skip();
          return;
        }
        const recall = freshD4Recall as Recall;
        if (recall.asr === 0) {
          console.warn(
            `[${vendor}] FRESH D4 ROW OWNERSHIP UNMEASURED: ASR recalled 0/${recall.total} truth interjections. SKIPPED, not passed.`
          );
          ctx.skip();
          return;
        }
        expect(recall.missed, 'fresh ASR-recalled interjections without their own row').toEqual([]);
        expect(recall.unnamed, 'fresh interjection rows without an owner').toEqual([]);
      });
    }
  );
}

/**
 * Every vendor above can skip, and a run where all three skipped would report no
 * failure at all. A gate that goes quiet when the fixture directory is empty is
 * the failure mode this file exists to avoid, so when the inputs *are* here this
 * asserts they can still express D3 and D4.
 *
 * When they are not here it skips, loudly, naming every absent path and the
 * command for it. It used to fail instead, and that was wrong in a way worth
 * spelling out: `.qa-fixtures/` is gitignored, so absent is the normal state on
 * every machine that has not run the generators, and CI. The gate was therefore
 * red for a reason no change to this repository could fix — a red that trains
 * readers to ignore reds, which costs more than the silence it was guarding
 * against. Loud and skipped keeps both properties: nobody reads a pass, and
 * nobody has to fix an unfixable failure.
 */
it('the local QA fixtures can express D3 and D4 at all', (ctx) => {
  if (TRUTH_WORDS.length === 0 || legacyCapability.size === 0) {
    console.warn(
      [
        'D3/D4 NOT MEASURED on any vendor: no scoreable input is present here, so this suite',
        'SKIPPED — it did not pass.',
        `\n    ${MISSING.join('\n    ')}`,
      ].join(' ')
    );
    ctx.skip();
    return;
  }
  expect(
    INTERJECTIONS.length,
    `the window holds ${TRUTH_TURNS.length} truth turns and no 1-3 s interjection between two ` +
      `other speakers, so D4 has no target in ${WINDOW_LENGTH_SEC} s of AMI ES2004a`
  ).toBeGreaterThan(0);
  const named = INTERJECTIONS.map(
    (turn) => `${turn.speaker} ${sec(turn.startMs, 2)}-${sec(turn.endMs, 2)}`
  ).join(', ');
  console.info(
    `[truth] windowed words=${TRUTH_WORDS.length} turns=${TRUTH_TURNS.length} ` +
      `interjections 1-3s=${INTERJECTIONS.length} 0.3-3.0s=${SHORT_TURNS.length} (${named})`
  );
  console.info(`[truth] scoreable legacy diagnostics: ${[...legacyCapability.keys()].join(', ')}`);
});

it('at least one generation-bound capture can enter fresh D3/D4 acceptance', (ctx) => {
  if (TRUTH_WORDS.length === 0 || freshD4Capability.size === 0) {
    console.warn(
      'FRESH D3/D4 UNMEASURED on every vendor: no verified capture has measurable stable membership plus a nonzero ASR-recalled 1-3 s denominator. SKIPPED, not passed.'
    );
    ctx.skip();
    return;
  }
  expect([...freshD4Capability.values()].every((asrDenominator) => asrDenominator > 0)).toBe(true);
});

/**
 * The turn-continuity gate, measured against the defect it exists to catch.
 *
 * The gate above scores captures, and a capture is a fixed file: reverting a
 * Rust change cannot turn it red, so "it fails without the fix" cannot be shown
 * there. It is shown here instead, on the scorer itself, with the two renderings
 * of one sentence side by side — the one the owner has now, and the one commit
 * 4d4aed6 gave them.
 *
 * These need no fixtures and run on a fresh clone, which is also the point: the
 * instrument stays honest where the captures are absent.
 */
describe('rows per continuous same-speaker turn', () => {
  const scoredRow = (
    startMs: number,
    endMs: number,
    text: string,
    speakerId: string | null,
    label: string,
    truth: string | null = 'A'
  ): ScoredRow => ({
    row: {
      id: `row-${startMs}`,
      turnKey: `turn-${startMs}`,
      speakerId,
      startMs,
      endMs,
      text,
      speakerUpdatedAt: null,
      speakerUpdateReason: null,
      isComplete: true,
    },
    finals: [],
    words: new Map(truth ? [[truth, text.split(' ').length]] : []),
    truth,
    label,
  });

  const scoring = (rows: ScoredRow[]): Scored => ({
    rows,
    clusterTruth: new Map([['sp-a', 'A']]),
    scoredFinals: rows.length,
  });

  /** A bare `Sentence`, for tests that exercise `chainHasHeader` directly. */
  const syntheticSentence = (id: string, speakerId: string | null): Sentence => ({
    id,
    turnKey: `turn-${id}`,
    speakerId,
    startMs: 0,
    endMs: 1_000,
    text: id,
    speakerUpdatedAt: null,
    speakerUpdateReason: null,
    isComplete: true,
  });

  it('reads one sentence across several rows as one turn with one header', () => {
    const spans = monologueSpans(
      scoring([
        scoredRow(
          0,
          4_000,
          'So the first half of a sentence that keeps going,',
          'sp-a',
          'Speaker 1'
        ),
        scoredRow(4_100, 8_000, 'which never paused,', 'sp-a', 'Speaker 1'),
        scoredRow(8_050, 10_000, 'and simply continued.', 'sp-a', 'Speaker 1'),
      ])
    );

    expect(
      spans.map((span) => span.rows.length),
      'one continuous turn'
    ).toEqual([3]);
    expect(spans[0]?.headers, 'the reader is told once who is speaking').toBe(1);
    expect(spans[0]?.unattributedInterruptions, 'nothing here is unattributed').toBe(0);
  });

  it('does not count an unattributed interruption toward headers (DECISION 2)', () => {
    // 4d4aed6's shape exactly: the split lands where the owner was still
    // unresolved, so the row above says nobody. Row purity is perfect here —
    // every row holds only A's words — which is why the gates that existed
    // could not see it.
    //
    // Renamed and re-asserted for DECISION 2 (owner, 2026-08-22): this test
    // used to pin `headers === 2` (previously 3, before the bridge fix),
    // because the OLD rule counted the interruption's own row as a "header".
    // That is exactly the counting the trace/reviewer findings named as
    // wrong — an unattributed row is not a header, named or otherwise. Under
    // the new rule the interruption no longer inflates the count at all: it
    // is tracked as `unattributedInterruptions`, on its own line, and the
    // returning "and I might..." row is a legitimate bridged continuation
    // (LUM-0230 finding 1 / LUM-0192, already shipped), so it correctly does
    // not re-head either. The result is exactly one header for this whole
    // stretch — this shape is now rendered correctly, which is what both
    // fixes together were for.
    const spans = monologueSpans(
      scoring([
        scoredRow(
          0,
          4_000,
          'So the first half of a sentence that keeps going,',
          'sp-a',
          'Speaker 1'
        ),
        scoredRow(4_100, 5_000, 'uh,', null, 'Unknown speaker'),
        scoredRow(
          5_050,
          10_000,
          'and I might be able to do one that might be fun.',
          'sp-a',
          'Speaker 1'
        ),
      ])
    );

    expect(
      spans.map((span) => span.rows.length),
      'still one continuous turn'
    ).toEqual([3]);
    expect(
      spans[0]?.headers,
      'one named header for the whole stretch: the interruption no longer counts, and the bridged resume correctly does not re-head'
    ).toBe(1);
    expect(
      spans[0]?.unattributedInterruptions,
      'the interruption is tracked on its own line, not hidden and not counted as a header'
    ).toBe(1);
  });

  it('still counts a genuinely new named header for the same truth speaker, unlike a bridged resume', () => {
    // Unlike the bridged resume above, a *different* raw cluster id is not
    // proof of continuity (`continuesCanonicalSpeaker` keys on the raw id;
    // no identity map here) — so this is a genuine second header, and
    // DECISION 2 must still catch it. This is the shape the gate exists for:
    // the same real person, re-clustered mid-utterance, printed with their
    // name twice.
    const spans = monologueSpans(
      scoring([
        scoredRow(0, 4_000, 'First half, spoken by cluster sp-a.', 'sp-a', 'Speaker 1'),
        scoredRow(
          4_050,
          8_000,
          'Second half, same real person, a fresh cluster id.',
          'sp-a2',
          'Speaker 1'
        ),
      ])
    );

    expect(
      spans.map((span) => span.rows.length),
      'one continuous turn by truth'
    ).toEqual([2]);
    expect(
      spans[0]?.headers,
      'a different raw cluster id is a genuine new header, not a bridge — still a violation'
    ).toBe(2);
  });

  it('a span can still drop to zero headers because its own speaker bridges in from before it (DECISION 2, the zero-headers blind spot)', () => {
    // The independent-review shape (LUM-0192 2026-08-21, finding 6): a
    // truth-unscoreable row (no AMI word overlaps it) ends the first span;
    // the *next* span's only row is the identical raw cluster resuming
    // within the bridge envelope, so it renders as a continuation and never
    // gets its own header. `namedRows > 0` (there is a real, known speaker)
    // and `headers === 0` (nobody ever sees a header on *this span's own
    // rows*) — `monologueSpans` still measures that exactly as before.
    const scored = scoring([
      scoredRow(0, 2_000, 'Established once.', 'sp-a', 'Speaker 1'),
      scoredRow(2_050, 2_400, 'gap', null, 'Unknown speaker', null),
      scoredRow(
        2_500,
        6_000,
        'Resumes, unlabelled because the display marks it a continuation.',
        'sp-a',
        'Speaker 1'
      ),
    ]);
    const spans = monologueSpans(scored);

    expect(
      spans.map((span) => span.rows.length),
      'two spans: the truth-unscoreable gap row belongs to neither'
    ).toEqual([1, 1]);
    expect(spans[1]?.namedRows, 'the second span does have an identifiable speaker').toBe(1);
    expect(
      spans[1]?.headers,
      "the span's own speaker never gets a header inside it: the resume is a bridged continuation"
    ).toBe(0);

    // But per the follow-up ruling (owner, 2026-08-22), a span-level zero is
    // not yet a failure: the reader saw "Speaker 1" at the top of span 0, and
    // this row is still, visibly, part of that same joined paragraph — the
    // header exists, just one span back. `chainHasHeader` must say so, which
    // is what keeps this exact shape (and the real speechmatics/elevenlabs
    // cases it was modelled on) from tripping the real assertion.
    const marked = markSpeakerContinuations(scored.rows.map((row) => row.row));
    expect(
      chainHasHeader(marked, spans[1]?.firstRowIndex ?? -1),
      "span 0's header covers this bridged row too — not a genuinely nameless chain"
    ).toBe(true);
  });

  it('chainHasHeader finds a header several skips back across an honest bridge', () => {
    const marked: Sentence[] = [
      { ...syntheticSentence('a', 'sp-a'), continuesSpeaker: false },
      { ...syntheticSentence('gap-1', null), continuesSpeaker: false },
      { ...syntheticSentence('gap-2', null), continuesSpeaker: false },
      { ...syntheticSentence('b', 'sp-a'), continuesSpeaker: true },
    ];
    expect(chainHasHeader(marked, 3)).toBe(true);
  });

  it('chainHasHeader is a genuine check, not a tautology: it returns false when no origin exists', () => {
    // This shape cannot arise from `markSpeakerContinuations` itself (the
    // rationale at `chainHasHeader`'s definition explains why), which is
    // exactly why it has to be hand-built rather than produced through
    // `monologueSpans` — it stands for the regression `chainHasHeader` exists
    // to catch: every row in the chain marked as continuing, with no origin
    // header anywhere, the way a hole in `stepSpeakerContinuation`'s own
    // state tracking would look.
    const marked: Sentence[] = [
      { ...syntheticSentence('a', 'sp-a'), continuesSpeaker: true },
      { ...syntheticSentence('b', 'sp-a'), continuesSpeaker: true },
    ];
    expect(chainHasHeader(marked, 1)).toBe(false);
  });

  it('lets a real pause start a new turn without counting it as a split', () => {
    // A gap at or over the truth layer's own 0.5 s turn break is a boundary in
    // the room, not in the caption. Printing the name again after one is
    // correct, and a gate that called it a defect would be unsatisfiable.
    const spans = monologueSpans(
      scoring([
        scoredRow(0, 4_000, 'First thing.', 'sp-a', 'Speaker 1'),
        scoredRow(4_000 + TURN_GAP_MS, 8_000, 'Second thing.', 'sp-a', 'Speaker 1'),
      ])
    );

    expect(
      spans.map((span) => span.rows.length),
      'two turns, not one split turn'
    ).toEqual([1, 1]);
  });
});

/**
 * `classifyMislabelled`/`mislabelMargin`, measured against the exact shapes
 * `mislabel-trace.md` found, so DECISION 1's floor is pinned in both
 * directions without needing a paid capture to prove it.
 */
describe('the mislabel floor (DECISION 1)', () => {
  const clusterOnly = (speakerId: string, engineTruth: string | null) =>
    new Map<string, string | null>([[speakerId, engineTruth]]);

  const rowWithWords = (
    speakerId: string,
    truth: string | null,
    words: Record<string, number>
  ): ScoredRow => ({
    row: {
      id: `row-${speakerId}`,
      turnKey: `turn-${speakerId}`,
      speakerId,
      startMs: 35_400,
      endMs: 37_500,
      text: 'text',
      speakerUpdatedAt: null,
      speakerUpdateReason: null,
      isComplete: true,
    },
    finals: [],
    words: new Map(Object.entries(words)),
    truth,
    label: speakerId,
  });

  it("still counts a real mislabel: the trace's own numbers (6 credited A words, 0 for the label)", () => {
    // Speechmatics 35.4-37.5s from mislabel-trace.md: the row's truth is A
    // with 6 credited words (never a tie — every final's own majority landed
    // on A), the row's raw cluster is mostly B, and B is never credited a
    // single word within this row (every tie inside a member final resolved
    // away from B, toward A). Margin 6 clears the floor.
    const row = rowWithWords('cluster-b', 'A', { A: 6 });
    const { mislabelled, vendorMixed } = classifyMislabelled([row], clusterOnly('cluster-b', 'B'));
    expect(mislabelled, 'the one genuine engine error the trace found still trips').toHaveLength(1);
    expect(vendorMixed).toHaveLength(0);
  });

  it('counts a mislabel right at the floor: a 2-word margin is enough', () => {
    const row = rowWithWords('cluster-x', 'A', { A: 3, B: 1 });
    const { mislabelled, vendorMixed } = classifyMislabelled([row], clusterOnly('cluster-x', 'B'));
    expect(mislabelled).toHaveLength(1);
    expect(vendorMixed).toHaveLength(0);
  });

  it('does not count a 1:1 tie: the four vendor-mixed rows from the trace', () => {
    // speechmatics 35.1-35.4s / 37.5-38.2s / 110.6-111.0s and elevenlabs
    // 84.0-84.5s: each row's only credited word is a 1:1 midpoint tie inside
    // one vendor final, broken alphabetically by `majority()`. Margin 0.
    const row = rowWithWords('cluster-d', 'A', { A: 1 });
    const { mislabelled, vendorMixed } = classifyMislabelled([row], clusterOnly('cluster-d', 'D'));
    expect(mislabelled, 'a tie is vendor-mixed, not a mislabel').toHaveLength(0);
    expect(vendorMixed).toHaveLength(1);
  });

  it('does not count a one-word margin either', () => {
    const row = rowWithWords('cluster-d', 'A', { A: 2, D: 1 });
    const { mislabelled, vendorMixed } = classifyMislabelled([row], clusterOnly('cluster-d', 'D'));
    expect(mislabelled, 'a one-word margin is still boundary rounding').toHaveLength(0);
    expect(vendorMixed).toHaveLength(1);
  });

  it('never hides a disagreeing row: it lands in exactly one of the two printed buckets', () => {
    const tie = rowWithWords('cluster-d', 'A', { A: 1 });
    const real = rowWithWords('cluster-b', 'A', { A: 6 });
    const { mislabelled, vendorMixed } = classifyMislabelled(
      [tie, real],
      new Map([
        ['cluster-d', 'D'],
        ['cluster-b', 'B'],
      ])
    );
    expect(
      mislabelled.length + vendorMixed.length,
      'every disagreeing row is accounted for, mislabelled or vendor-mixed, never neither'
    ).toBe(2);
  });
});

describe('cross-vendor row-truth acceptance', () => {
  it.each(CROSS_VENDOR_LIVE_ACCEPTANCE_VENDORS)(
    '%s has pure rows and a non-vacuous owned-interjection denominator',
    (vendor) => {
      const score = scoreCrossVendorAcceptance(createCrossVendorAcceptanceFixture(vendor));
      expect(score.verdict).toBe('pass');
      expect(score.checks.row_purity).toMatchObject({
        status: 'pass',
        numerator: 8,
        denominator: 8,
      });
      expect(score.checks.interjection_own_row).toMatchObject({
        status: 'pass',
        numerator: 1,
        denominator: 1,
      });
    }
  );

  it.each(
    CROSS_VENDOR_LIVE_ACCEPTANCE_VENDORS.flatMap(
      (vendor) =>
        [
          [vendor, 'cross_speaker_row', 'row_purity'],
          [vendor, 'interjection_absorbed', 'interjection_own_row'],
          [vendor, 'interjection_denominator_missing', 'interjection_own_row'],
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
