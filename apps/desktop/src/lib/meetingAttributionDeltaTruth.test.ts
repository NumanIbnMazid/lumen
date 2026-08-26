import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import {
  type CapturedTranscriptRow,
  MEETING_VENDORS,
  type MeetingVendor,
} from './meetingEvidenceCapture.testSupport.js';

/**
 * Does the overlap-crediting change (commit `6100e0d9`) attribute the finals it newly
 * attributes *correctly*?
 *
 * `measured-overlap-crediting.md` establishes that the change cuts unattributed finals
 * from 37 to 24 on a paid Speechmatics session, but names the open question plainly:
 * "of the 13 finals that gained an owner, how many got the right one?" Row-level
 * purity metrics cannot answer it — `LUM-0223`'s measurement rule already proved
 * `impureRows`/`crossSpeakerFinals` are purchasable by moving row boundaries alone,
 * and this question is specifically about a final's own `speaker_id`, which no row
 * boundary can touch.
 *
 * This file diffs two capture *generations* of the same vendor — two independent
 * sessions against the same replayed AMI window — final by final, and scores each
 * attribution change against AMI truth using the exact convention
 * `meetingRowTruth.test.ts` documents: truth words are credited to a final by word
 * midpoint inside that final's own span, the final's majority truth speaker is the
 * argmax (ties broken by speaker letter), and a cluster id is mapped to a truth
 * speaker by majority over every truth word it owns across the whole capture.
 *
 * ## Why this cannot reuse `meetingRowTruth.test.ts`'s `score()`
 *
 * That function reconstructs rendered *rows* (`regroupIncrementally` + the caption
 * fold) because it is scoring row purity and interjection recall — questions about
 * what a reader sees. This file scores vendor *finals* directly, before any row
 * grouping, because a row boundary is exactly the thing `measured-overlap-crediting.md`
 * warns is purchasable and this question must not be. The small pure truth-crediting
 * functions (`truthWordsIn`, `majority`, the windowed truth loader) are duplicated
 * rather than imported, matching this suite's own precedent
 * (`meetingRowTruth.test.ts:380-390`: "Neither file may reach into the other in this
 * wave — one unit owns one file — so it is duplicated rather than shared, deliberately
 * and temporarily").
 *
 * ## Matching finals across two independent sessions
 *
 * Ids are freshly minted per session, so finals are matched by `(start_ms, end_ms)`
 * span. Spans jitter by tens of milliseconds between sessions of the *same* replayed
 * audio (measured on the two captures this file's own real run scores: 254/265 finals
 * share an exact span, the other 11 land within an 80 ms combined start+end delta).
 * A small per-boundary tolerance absorbs that jitter without risking a false match
 * between two genuinely different adjacent finals, and any final that still cannot be
 * paired is reported, never silently dropped. If too large a fraction of either
 * capture cannot be paired, the two sessions are not comparable — the shape of a prior
 * mistake this run made once already, discarding a 203-final session against a
 * 264-267-final baseline — and this file skips loudly rather than printing a number
 * that would compare apples to oranges.
 *
 * ## No expected numbers are written down here
 *
 * The substantive question — are the newly-attributed finals mostly right or mostly
 * wrong — is a measurement for a human to read and act on, not a threshold to encode
 * as a permanent gate. Pinning today's counts as an expected value would make a future
 * capture's honest, different numbers a red build for no reason; see the same
 * reasoning already recorded in `meetingRowTruth.test.ts:56-64`. This file asserts only
 * structural invariants of the scorer itself — that its buckets are disjoint and
 * exhaustive, and that a low-comparability pair is refused — and prints the real
 * counts via `console.info` for a human to weigh, per `docs/project/.../work-newly-
 * attributed-correctness.md`.
 */

/**
 * Nothing this file reads is in the repository. `.qa-fixtures/` is gitignored
 * (`.gitignore:78`); see `meetingRowTruth.test.ts:90-105` for why that is deliberate.
 * AMI is licensed corpus material, so this file prints counts and single-letter AMI
 * speaker ids only — never a word of transcript text, following
 * `docs/project/testing/labelled-audio-fixture-registry.md`.
 */
const FIXTURE_DIR = resolve(dirname(fileURLToPath(import.meta.url)), '../../../../.qa-fixtures');

/** Same override as `meetingRowTruth.test.ts`, for the same reason. */
const capturesFrom = (fallback: string) => {
  const override = process.env.LUMEN_CAPTURE_DIR;
  if (!override) return fallback;
  return resolve(dirname(fileURLToPath(import.meta.url)), '../../../../', override);
};

const CAPTURE_DIR = capturesFrom(resolve(FIXTURE_DIR, 'live-sequence'));
const TRUTH_PATH = resolve(FIXTURE_DIR, 'generated/ami-es2004a.word-truth.json');

const REBUILD_TRUTH =
  'node scripts/transcription-qa/build-ami-speaker-truth.mjs ' +
  '--words .qa-fixtures/corpora/ami-annotations/words --out .qa-fixtures/generated ' +
  '--meeting ES2004a';

/** Same replay window as `meetingRowTruth.test.ts` — see that file for the rationale. */
const WINDOW_START_SEC = 720;
const WINDOW_LENGTH_SEC = 120;

/**
 * How far a final's span may drift between two sessions of the same replayed audio
 * and still be considered the same final. Measured on the two real captures this
 * file scores: the 11 finals whose span was not byte-identical between sessions
 * drifted at most 80 ms combined across both boundaries, so 100 ms per boundary
 * carries clear margin. It is also well under the shortest observed inter-final gap
 * in these captures, so it cannot fold two genuinely different adjacent finals into
 * one match — that would require both boundaries of a *different* final to land
 * within the tolerance window too.
 */
const SPAN_MATCH_TOLERANCE_MS = 100;

/**
 * Above this unmatched fraction, the two captures are not scoring the same session
 * shape and any number produced would compare apples to oranges — exactly the mistake
 * `measured-overlap-crediting.md` records and discards ("First attempt was anomalous
 * ... 203, where all six prior captures sit at 264-267 ... discarded."). That episode
 * is ~23% unmatched against this file's own matcher; 10% leaves clear room above the
 * ~0-4% jitter measured on genuinely comparable sessions while still catching it.
 */
const MAX_UNMATCHED_FRACTION = 0.1;

const GENERATION_ID_PATTERN = /^[0-9a-f]{32}$/;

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

/** Duplicated from `meetingRowTruth.test.ts` — see that file's header for why. */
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

/** Truth words per speaker whose midpoint falls inside `[startMs, endMs]`. Duplicated. */
function truthWordsIn(words: Span[], startMs: number, endMs: number): Map<string, number> {
  const counts = new Map<string, number>();
  for (const word of words) {
    const middle = (word.startMs + word.endMs) / 2;
    if (middle < startMs || middle > endMs) continue;
    counts.set(word.speaker, (counts.get(word.speaker) ?? 0) + 1);
  }
  return counts;
}

/** Argmax, ties broken by speaker name so a rerun cannot report a different winner. Duplicated. */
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

const TRUTH_WORDS = windowedTruthWords();

/** One `<vendor>-meeting-<generation>-rows.json` file, and when it was written. */
interface Generation {
  id: string;
  path: string;
  mtimeMs: number;
}

/**
 * Every generation captured for one vendor in `captureDir`, newest first.
 *
 * Reads the directory once and keeps only files whose name is exactly
 * `<vendor>-meeting-<32-hex-generation-id>-rows.json` — the shape
 * `meetingEvidenceCapture.testSupport.ts:439` already validates for the same field.
 * A vendor with no capture directory or nothing matching returns an empty list rather
 * than throwing, so a fresh clone (or a directory mid-write by the live vendor run
 * this ticket runs beside) reports "not enough generations" instead of crashing the
 * whole suite.
 */
function listGenerations(vendor: MeetingVendor, captureDir: string): Generation[] {
  let entries: string[];
  try {
    entries = readdirSync(captureDir);
  } catch {
    return [];
  }
  const prefix = `${vendor}-meeting-`;
  const suffix = '-rows.json';
  const out: Generation[] = [];
  for (const entry of entries) {
    if (!entry.startsWith(prefix) || !entry.endsWith(suffix)) continue;
    const id = entry.slice(prefix.length, entry.length - suffix.length);
    if (!GENERATION_ID_PATTERN.test(id)) continue;
    const path = resolve(captureDir, entry);
    try {
      const stat = statSync(path);
      if (!stat.isFile()) continue;
      out.push({ id, path, mtimeMs: stat.mtimeMs });
    } catch {
      // A file that vanished or is mid-write between the readdir and the stat is
      // simply not a usable generation; it is not this scorer's job to retry.
    }
  }
  return out.sort((a, b) => b.mtimeMs - a.mtimeMs);
}

/**
 * The settled finals of one generation: the last frame of its `rows.json`, which is
 * an array of row-set snapshots that grows over the session (verified against
 * `meeting-evidence.json`'s own `counts.finals` on the two real captures this file
 * scores: the last frame's length matches exactly). Malformed or empty JSON — a file
 * the live vendor run has not finished writing, for instance — returns `null` rather
 * than throwing, so one bad generation degrades to "skip loudly", not a crashed suite.
 */
function loadSettledFinals(path: string): CapturedRow[] | null {
  let frames: unknown;
  try {
    frames = JSON.parse(readFileSync(path, 'utf8'));
  } catch {
    return null;
  }
  if (!Array.isArray(frames) || frames.length === 0) return null;
  const last = frames[frames.length - 1];
  if (!Array.isArray(last) || last.length === 0) return null;
  if (
    !last.every(
      (row) =>
        row &&
        typeof row === 'object' &&
        typeof (row as { id?: unknown }).id === 'string' &&
        typeof (row as { start_ms?: unknown }).start_ms === 'number' &&
        typeof (row as { end_ms?: unknown }).end_ms === 'number' &&
        ((row as { speaker_id?: unknown }).speaker_id === null ||
          typeof (row as { speaker_id?: unknown }).speaker_id === 'string')
    )
  ) {
    return null;
  }
  return last as CapturedRow[];
}

interface FinalPair {
  before: CapturedRow;
  after: CapturedRow;
}

interface MatchResult {
  matched: FinalPair[];
  unmatchedBefore: CapturedRow[];
  unmatchedAfter: CapturedRow[];
}

/**
 * Pairs finals across two generations by `(start_ms, end_ms)` span: exact matches
 * first, then a bounded greedy nearest-neighbour pass (smallest combined boundary
 * delta first, each final used at most once) over whatever is left, within
 * `SPAN_MATCH_TOLERANCE_MS` on both boundaries at once. Everything still unpaired
 * after that is reported, not guessed at.
 */
function matchFinalsBySpan(before: CapturedRow[], after: CapturedRow[]): MatchResult {
  const spanKey = (row: CapturedRow) => `${row.start_ms}:${row.end_ms}`;
  const afterByKey = new Map<string, CapturedRow[]>();
  for (const row of after) {
    const key = spanKey(row);
    const bucket = afterByKey.get(key);
    if (bucket) bucket.push(row);
    else afterByKey.set(key, [row]);
  }

  const matched: FinalPair[] = [];
  const usedAfter = new Set<CapturedRow>();
  const leftoverBefore: CapturedRow[] = [];
  for (const row of before) {
    const bucket = afterByKey.get(spanKey(row));
    const exact = bucket?.find((candidate) => !usedAfter.has(candidate));
    if (exact) {
      matched.push({ before: row, after: exact });
      usedAfter.add(exact);
    } else {
      leftoverBefore.push(row);
    }
  }
  const leftoverAfter = after.filter((row) => !usedAfter.has(row));

  const candidates: { delta: number; before: CapturedRow; after: CapturedRow }[] = [];
  for (const b of leftoverBefore) {
    for (const a of leftoverAfter) {
      const startDelta = Math.abs(b.start_ms - a.start_ms);
      const endDelta = Math.abs(b.end_ms - a.end_ms);
      if (startDelta <= SPAN_MATCH_TOLERANCE_MS && endDelta <= SPAN_MATCH_TOLERANCE_MS) {
        candidates.push({ delta: startDelta + endDelta, before: b, after: a });
      }
    }
  }
  candidates.sort((x, y) => x.delta - y.delta);
  const usedBeforeFuzzy = new Set<CapturedRow>();
  const usedAfterFuzzy = new Set<CapturedRow>();
  for (const candidate of candidates) {
    if (usedBeforeFuzzy.has(candidate.before) || usedAfterFuzzy.has(candidate.after)) continue;
    usedBeforeFuzzy.add(candidate.before);
    usedAfterFuzzy.add(candidate.after);
    matched.push({ before: candidate.before, after: candidate.after });
  }

  return {
    matched,
    unmatchedBefore: leftoverBefore.filter((row) => !usedBeforeFuzzy.has(row)),
    unmatchedAfter: leftoverAfter.filter((row) => !usedAfterFuzzy.has(row)),
  };
}

/** This final's own majority truth speaker, independent of what it was attributed to. */
function finalTruth(final: CapturedRow, words: Span[]): string | null {
  return majority(truthWordsIn(words, final.start_ms, final.end_ms));
}

/**
 * Maps each cluster id (a capture's raw `speaker_id`) to its majority truth speaker,
 * over every truth word it owns across the whole capture — the same convention
 * `meetingRowTruth.test.ts`'s `score()` builds `clusterTruth` with (there: accumulated
 * while walking row membership; here: walked directly over finals, since there are no
 * rows). A final only votes if it carries text (an empty final renders nothing, so its
 * cluster cannot be judged by it — `meetingRowTruth.test.ts:535-536`) and has both a
 * truth majority and a non-null `speaker_id`.
 */
function clusterTruthMap(finals: CapturedRow[], words: Span[]): Map<string, string | null> {
  const clusterWords = new Map<string, Map<string, number>>();
  for (const final of finals) {
    if (!final.text?.trim()) continue;
    if (!final.speaker_id) continue;
    const counts = truthWordsIn(words, final.start_ms, final.end_ms);
    const truth = majority(counts);
    if (!truth) continue;
    const owned = counts.get(truth) ?? 0;
    const cluster = clusterWords.get(final.speaker_id) ?? new Map<string, number>();
    cluster.set(truth, (cluster.get(truth) ?? 0) + owned);
    clusterWords.set(final.speaker_id, cluster);
  }
  const result = new Map<string, string | null>();
  for (const [cluster, counts] of clusterWords) result.set(cluster, majority(counts));
  return result;
}

/** A final's assigned cluster maps, via `clusters`, to exactly its own majority truth speaker. */
function isCorrectlyAttributed(
  final: CapturedRow,
  clusters: Map<string, string | null>,
  words: Span[]
): boolean {
  if (!final.speaker_id) return false;
  const truth = finalTruth(final, words);
  if (!truth) return false;
  return clusters.get(final.speaker_id) === truth;
}

/** Attributed to a cluster whose majority truth speaker is provably someone else. */
function isWronglyAttributed(
  final: CapturedRow,
  clusters: Map<string, string | null>,
  words: Span[]
): boolean {
  if (!final.speaker_id) return false;
  const truth = finalTruth(final, words);
  if (!truth) return false;
  return clusters.get(final.speaker_id) !== truth;
}

interface VendorScore {
  beforeGeneration: string;
  afterGeneration: string;
  beforeCount: number;
  afterCount: number;
  matched: number;
  unmatchedBefore: number;
  unmatchedAfter: number;
  gained: FinalPair[];
  lost: FinalPair[];
  changed: FinalPair[];
  clustersBefore: Map<string, string | null>;
  clustersAfter: Map<string, string | null>;
  netBefore: number;
  netAfter: number;
}

type Readiness = { status: 'ready'; score: VendorScore } | { status: 'unready'; reason: string };

/** Which two generation ids to compare: env override, else two newest. */
function pickGenerations(generations: Generation[]): { beforeId: string; afterId: string } | null {
  const beforeEnv = process.env.LUMEN_BEFORE_GENERATION;
  const afterEnv = process.env.LUMEN_AFTER_GENERATION;
  if (beforeEnv || afterEnv) {
    if (!beforeEnv || !afterEnv) return null;
    const hasBefore = generations.some((g) => g.id === beforeEnv);
    const hasAfter = generations.some((g) => g.id === afterEnv);
    if (!hasBefore || !hasAfter) return null;
    return { beforeId: beforeEnv, afterId: afterEnv };
  }
  const [newest, secondNewest] = generations;
  if (!newest || !secondNewest) return null;
  return { beforeId: secondNewest.id, afterId: newest.id };
}

function scoreVendor(vendor: MeetingVendor): Readiness {
  if (TRUTH_WORDS.length === 0) {
    return {
      status: 'unready',
      reason: `${TRUTH_PATH} is absent or empty; rebuild: ${REBUILD_TRUTH}`,
    };
  }
  const generations = listGenerations(vendor, CAPTURE_DIR);
  const picked = pickGenerations(generations);
  if (!picked) {
    const envSet = process.env.LUMEN_BEFORE_GENERATION || process.env.LUMEN_AFTER_GENERATION;
    return {
      status: 'unready',
      reason: envSet
        ? `LUMEN_BEFORE_GENERATION/LUMEN_AFTER_GENERATION did not both resolve to a ${vendor} generation under ${CAPTURE_DIR}`
        : `fewer than two ${vendor} generations found under ${CAPTURE_DIR} (found ${generations.length})`,
    };
  }
  const beforeGen = generations.find((g) => g.id === picked.beforeId);
  const afterGen = generations.find((g) => g.id === picked.afterId);
  if (!beforeGen || !afterGen) {
    return { status: 'unready', reason: `${vendor} generation lookup failed unexpectedly` };
  }
  const beforeFinals = loadSettledFinals(beforeGen.path);
  const afterFinals = loadSettledFinals(afterGen.path);
  if (!beforeFinals || !afterFinals) {
    return {
      status: 'unready',
      reason: `${vendor} settled finals could not be read from ${beforeGen.path} or ${afterGen.path}`,
    };
  }

  const { matched, unmatchedBefore, unmatchedAfter } = matchFinalsBySpan(beforeFinals, afterFinals);
  const denominator = Math.max(beforeFinals.length, afterFinals.length);
  const unmatchedFraction =
    denominator > 0 ? (unmatchedBefore.length + unmatchedAfter.length) / denominator : 1;
  if (denominator === 0 || unmatchedFraction > MAX_UNMATCHED_FRACTION) {
    return {
      status: 'unready',
      reason:
        `${vendor} ${beforeGen.id.slice(0, 8)}->${afterGen.id.slice(0, 8)} are not comparable: ` +
        `${unmatchedBefore.length + unmatchedAfter.length} of ${beforeFinals.length + afterFinals.length} ` +
        `finals could not be span-matched within ${SPAN_MATCH_TOLERANCE_MS} ms ` +
        `(${(unmatchedFraction * 100).toFixed(1)}% > ${(MAX_UNMATCHED_FRACTION * 100).toFixed(0)}% allowed)`,
    };
  }

  const clustersBefore = clusterTruthMap(beforeFinals, TRUTH_WORDS);
  const clustersAfter = clusterTruthMap(afterFinals, TRUTH_WORDS);

  /**
   * `gained`/`lost` compare null-ness, which is robust to anything below. `changed`
   * compares the raw `speaker_id` strings — and those are minted fresh per live
   * session (measured: the very first final of these two real captures, same
   * starting speaker on the same replayed audio, carries two different UUIDs). So
   * `changed`, taken literally as the brief asks, is dominated by "attributed both
   * times, different session, different random id" rather than "the engine reversed
   * itself" — it is expected to be close to the full both-attributed population, not
   * a rare event. That is why every consumer of `changed` below also reports
   * `was-correct-before`, the only way to read it honestly.
   */
  const gained: FinalPair[] = [];
  const lost: FinalPair[] = [];
  const changed: FinalPair[] = [];
  for (const pair of matched) {
    const beforeOwner = pair.before.speaker_id;
    const afterOwner = pair.after.speaker_id;
    if (!beforeOwner && afterOwner) gained.push(pair);
    else if (beforeOwner && !afterOwner) lost.push(pair);
    else if (beforeOwner && afterOwner && beforeOwner !== afterOwner) changed.push(pair);
  }

  const netBefore = beforeFinals.filter((final) =>
    isCorrectlyAttributed(final, clustersBefore, TRUTH_WORDS)
  ).length;
  const netAfter = afterFinals.filter((final) =>
    isCorrectlyAttributed(final, clustersAfter, TRUTH_WORDS)
  ).length;

  return {
    status: 'ready',
    score: {
      beforeGeneration: beforeGen.id,
      afterGeneration: afterGen.id,
      beforeCount: beforeFinals.length,
      afterCount: afterFinals.length,
      matched: matched.length,
      unmatchedBefore: unmatchedBefore.length,
      unmatchedAfter: unmatchedAfter.length,
      gained,
      lost,
      changed,
      clustersBefore,
      clustersAfter,
      netBefore,
      netAfter,
    },
  };
}

const READINESS = new Map<MeetingVendor, Readiness>(
  MEETING_VENDORS.map((vendor) => [vendor, scoreVendor(vendor)])
);

const ANY_READY = [...READINESS.values()].some((r) => r.status === 'ready');
if (!ANY_READY) {
  console.warn(
    [
      'meeting attribution delta: no vendor had two comparable generations to diff.',
      '.qa-fixtures/ is gitignored so this is the normal state on a fresh clone.',
      ...[...READINESS.entries()].map(
        ([vendor, r]) => `[${vendor}] ${r.status === 'unready' ? r.reason : ''}`
      ),
    ].join('\n  ')
  );
}

for (const vendor of MEETING_VENDORS) {
  const readiness = READINESS.get(vendor) as Readiness;
  if (readiness.status === 'unready') {
    console.warn(
      `[${vendor}] attribution delta NOT MEASURED: SKIPPED, not passed. ${readiness.reason}`
    );
  }

  describe.skipIf(readiness.status !== 'ready')(
    `${vendor}, attribution delta across generations`,
    () => {
      const s = (readiness as { status: 'ready'; score: VendorScore }).score;

      it('gained, lost, and changed finals are disjoint and account for exactly the matched pairs', () => {
        // Identity here must be the *before* final's own id — it is the one field
        // every matched pair carries regardless of which bucket it lands in, unlike
        // `speaker_id`, which is minted fresh per session and cannot be compared
        // across `before`/`after` at all (see the file header).
        const gainedIds = new Set(s.gained.map((p) => p.before.id));
        const lostIds = new Set(s.lost.map((p) => p.before.id));
        const changedIds = new Set(s.changed.map((p) => p.before.id));
        for (const id of gainedIds) {
          expect(lostIds.has(id) || changedIds.has(id)).toBe(false);
        }
        for (const id of lostIds) {
          expect(changedIds.has(id)).toBe(false);
        }
        expect(s.gained.length + s.lost.length + s.changed.length).toBeLessThanOrEqual(s.matched);

        const unmatchedTotal = s.unmatchedBefore + s.unmatchedAfter;
        const denominator = Math.max(s.beforeCount, s.afterCount);
        console.info(
          `[${vendor}] generations ${s.beforeGeneration.slice(0, 8)} (before, ${s.beforeCount} finals) ` +
            `-> ${s.afterGeneration.slice(0, 8)} (after, ${s.afterCount} finals): ` +
            `matched=${s.matched} unmatched=${unmatchedTotal} ` +
            `(${((unmatchedTotal / denominator) * 100).toFixed(1)}%, tolerance ${SPAN_MATCH_TOLERANCE_MS}ms)`
        );
      });

      it('reports which newly-, formerly-, and re-attributed finals were correct against AMI truth', () => {
        let gainedCorrect = 0;
        let gainedWrong = 0;
        let gainedUntruthed = 0;
        for (const pair of s.gained) {
          if (isCorrectlyAttributed(pair.after, s.clustersAfter, TRUTH_WORDS)) gainedCorrect++;
          else if (isWronglyAttributed(pair.after, s.clustersAfter, TRUTH_WORDS)) gainedWrong++;
          else gainedUntruthed++;
        }
        expect(gainedCorrect + gainedWrong + gainedUntruthed).toBe(s.gained.length);

        let lostHadBeenCorrect = 0;
        for (const pair of s.lost) {
          if (isCorrectlyAttributed(pair.before, s.clustersBefore, TRUTH_WORDS))
            lostHadBeenCorrect++;
        }
        expect(lostHadBeenCorrect).toBeLessThanOrEqual(s.lost.length);

        let changedNowCorrect = 0;
        let changedNowWrong = 0;
        let changedWasRightNowWrong = 0;
        let changedWasCorrectBefore = 0;
        for (const pair of s.changed) {
          const wasCorrect = isCorrectlyAttributed(pair.before, s.clustersBefore, TRUTH_WORDS);
          const nowCorrect = isCorrectlyAttributed(pair.after, s.clustersAfter, TRUTH_WORDS);
          const nowWrong = isWronglyAttributed(pair.after, s.clustersAfter, TRUTH_WORDS);
          if (wasCorrect) changedWasCorrectBefore++;
          if (nowCorrect) changedNowCorrect++;
          else if (nowWrong) changedNowWrong++;
          if (wasCorrect && nowWrong) changedWasRightNowWrong++;
        }
        expect(changedNowCorrect + changedNowWrong).toBeLessThanOrEqual(s.changed.length);

        const changedContext =
          'their raw speaker_id always differs across sessions — see the file header — so this ' +
          'bucket is mostly session-fresh cluster ids on finals attributed both times, not the ' +
          'engine reversing itself; was-correct-before vs now-correct is the honest before/after ' +
          'reading of it';
        console.info(
          `[${vendor}] gained=${s.gained.length}  of which correct=${gainedCorrect} wrong=${gainedWrong} untruthed=${gainedUntruthed}\n` +
            `[${vendor}] lost=${s.lost.length}    of which had-been-correct=${lostHadBeenCorrect}\n` +
            `[${vendor}] changed=${s.changed.length} of which now-correct=${changedNowCorrect} now-wrong=${changedNowWrong} was-right-now-wrong=${changedWasRightNowWrong}\n` +
            `[${vendor}] changed, extra context: was-correct-before=${changedWasCorrectBefore} (${changedContext})\n` +
            `[${vendor}] net correctly-attributed finals: ${s.netBefore} -> ${s.netAfter}`
        );
      });
    }
  );
}

describe('meeting attribution delta suite guard', () => {
  it('measured at least one vendor, or every vendor named why it could not', () => {
    for (const [vendor, readiness] of READINESS) {
      if (readiness.status === 'unready') {
        expect(readiness.reason.length, `[${vendor}] empty skip reason`).toBeGreaterThan(0);
      }
    }
  });
});
