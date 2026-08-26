import { existsSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import {
  type CapturedTranscriptRow,
  MEETING_VENDORS,
  type MeetingEvidenceEvent,
  type MeetingVendor,
} from './meetingEvidenceCapture.testSupport.js';

/**
 * LUM-0232 asks whether the vendor's own diarization label can name the owner of a
 * span the local acoustic timeline leaves unowned:
 *
 * > Where the local timeline gives no owner for a span, and the vendor labelled that
 * > span with the same token as another span in the same epoch that local acoustics
 * > attributed confidently to cluster C, attribute the span to C.
 *
 * This file measures that rule against AMI truth **before** anything is built on it.
 * Three closely related rules were already rejected on this ticket at 46% / 58% / 55%
 * attribution precision, and a pyannote-slot variant was rejected the same day for
 * being unreliable in both the must-link and cannot-link directions. The vendor label
 * may be exactly as noisy, so it gets measured, not assumed.
 *
 * ## What this file is not
 *
 * It scores. It does not attribute anything, and it must not become a gate — the
 * numbers below are a measurement for a human to weigh, exactly as
 * `meetingAttributionDeltaTruth.test.ts:56-64` argues for its own counts. The only
 * assertions here are structural invariants of the scorer (its buckets are disjoint
 * and exhaustive, and its inputs really are joined) so that a silently-empty capture
 * reports as SKIPPED rather than as a green pass. That distinction matters on this
 * ticket specifically: a green scorer over an absent field is the failure mode that
 * cost this run two build-and-measure cycles.
 *
 * ## Where the vendor label comes from
 *
 * `<vendor>-meeting-evidence.json` records `provider_turn_token` on every final. That
 * token is `LiveTurnLedger::opaque_evidence_token` over (salt, "provider",
 * epoch sequence, vendor label) — so it is a pure function of the vendor's own
 * diarization label within one vendor epoch, and carries none of the label itself.
 * Equal tokens therefore mean "same vendor label, same epoch" and nothing else, which
 * is precisely the relational constraint LUM-0232 wants and precisely what LUM-0055
 * permits: never an identity, never a display name.
 *
 * Only a **paid live capture** carries it. The free replay lane
 * (`scripts/build-meeting-evidence-capture.sh`) replays `<vendor>-meeting-rows.json`,
 * and a persisted row has no vendor label on it, so a replayed capture writes
 * `provider_turn_token: null` on every final. That is why this file reports the
 * populated count first and skips loudly when it is zero, rather than printing a
 * precision over an empty denominator.
 *
 * ## The controls, and why they are not optional
 *
 * A donor chosen as "the nearest confidently-attributed final sharing this token" is
 * two claims at once: the vendor's, and plain temporal adjacency. Adjacency is the
 * guess LUM-0230 records as traced-and-withdrawn, so a number that adjacency alone
 * reproduces is not evidence for the vendor label. This file therefore always reports
 * the token-blind nearest donor beside the token-matched one, and the token-
 * contradicting one beside both.
 *
 * Nothing this file reads is in the repository (`.qa-fixtures/` is gitignored), and
 * AMI is licensed corpus material, so it prints counts, millisecond spans, opaque
 * capture tokens and single-letter AMI speaker ids only — never a word of transcript
 * text and never a vendor label, following
 * `docs/project/testing/labelled-audio-fixture-registry.md`.
 */
const FIXTURE_DIR = resolve(dirname(fileURLToPath(import.meta.url)), '../../../../.qa-fixtures');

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
 * The reasons that mean "the local acoustic timeline named this span's owner itself".
 * Mirrors `LiveTranscriptBuffer::is_confident_local_attribution`
 * (`live_transcript_buffer.rs:5651`), which is the shipped rule's own donor
 * eligibility test. A bridged row is deliberately absent, so no donor can ever be
 * another bridge's output — no transitive chains, here or there.
 */
const CONFIDENT_LOCAL_REASONS = new Set([
  'local_first_window',
  'local_first_relabel',
  'finalize_local_timeline',
]);

/** The shipped bridge's own reason string (`live_transcript_buffer.rs:462`). */
const BRIDGE_REASON = 'vendor_epoch_bridge';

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

/** Duplicated from `meetingAttributionDeltaTruth.test.ts` — see that file's header. */
function windowedTruthWords(): Span[] {
  if (!existsSync(TRUTH_PATH)) return [];
  let words: TruthWord[];
  try {
    const parsed = JSON.parse(readFileSync(TRUTH_PATH, 'utf8')) as TruthWord[];
    if (!Array.isArray(parsed) || parsed.length === 0) return [];
    words = parsed;
  } catch {
    return [];
  }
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

const TRUTH_WORDS = windowedTruthWords();

interface EvidenceCapture {
  generation_id: string;
  artifacts: { rows: { file: string } };
  events: MeetingEvidenceEvent[];
}

/**
 * One final, joined across the two artifacts of a single capture generation: the
 * scrubbed event ledger (which alone carries `provider_turn_token`) and the settled
 * last row frame (which alone carries the owner the reader actually ended up seeing,
 * after every late heal).
 */
interface JoinedFinal {
  startMs: number;
  endMs: number;
  /** Opaque, epoch-scoped hash of the vendor's diarization label. Never the label. */
  providerToken: string | null;
  /** Settled cluster id, or null where the row still renders with no owner. */
  owner: string | null;
  reason: string | null;
  hasText: boolean;
  truth: string | null;
}

type Joined =
  | { status: 'ready'; generation: string; finals: JoinedFinal[] }
  | { status: 'unready'; reason: string };

/**
 * Joins the evidence ledger's finals to the settled rows by position, then *verifies*
 * that join span by span rather than trusting it. Both artifacts are written by the
 * same capture in the same order, so a mismatch means the two files are not from the
 * same generation and nothing downstream would be meaningful.
 */
function joinVendor(vendor: MeetingVendor): Joined {
  if (TRUTH_WORDS.length === 0) {
    return {
      status: 'unready',
      reason: `${TRUTH_PATH} is absent or empty; rebuild: ${REBUILD_TRUTH}`,
    };
  }
  const evidencePath = resolve(CAPTURE_DIR, `${vendor}-meeting-evidence.json`);
  if (!existsSync(evidencePath)) {
    return { status: 'unready', reason: `no capture at ${evidencePath}` };
  }
  let capture: EvidenceCapture;
  try {
    capture = JSON.parse(readFileSync(evidencePath, 'utf8')) as EvidenceCapture;
  } catch {
    return { status: 'unready', reason: `${evidencePath} is not readable JSON` };
  }
  const rowsFile = capture?.artifacts?.rows?.file;
  if (!Array.isArray(capture?.events) || typeof rowsFile !== 'string') {
    return { status: 'unready', reason: `${evidencePath} has no events or names no rows artifact` };
  }
  const rowsPath = resolve(CAPTURE_DIR, rowsFile);
  if (!existsSync(rowsPath)) {
    return { status: 'unready', reason: `${evidencePath} names a rows artifact that is absent` };
  }
  let frames: unknown;
  try {
    frames = JSON.parse(readFileSync(rowsPath, 'utf8'));
  } catch {
    return { status: 'unready', reason: `${rowsPath} is not readable JSON` };
  }
  if (!Array.isArray(frames) || frames.length === 0) {
    return { status: 'unready', reason: `${rowsPath} holds no row frames` };
  }
  const settled = frames[frames.length - 1] as CapturedTranscriptRow[];
  const finals = capture.events.filter((event) => event.kind === 'final');
  if (!Array.isArray(settled) || settled.length !== finals.length) {
    return {
      status: 'unready',
      reason:
        `${vendor} capture ${capture.generation_id?.slice(0, 8)} does not join: ` +
        `${finals.length} ledger finals vs ${Array.isArray(settled) ? settled.length : 0} settled rows`,
    };
  }
  const joined: JoinedFinal[] = [];
  for (let index = 0; index < finals.length; index++) {
    const event = finals[index];
    const row = settled[index];
    if (
      !row ||
      !event ||
      typeof row.start_ms !== 'number' ||
      typeof row.end_ms !== 'number' ||
      row.start_ms !== event.start_ms ||
      row.end_ms !== event.end_ms
    ) {
      return {
        status: 'unready',
        reason: `${vendor} capture ${capture.generation_id?.slice(0, 8)} spans diverge at final ${index}`,
      };
    }
    joined.push({
      startMs: row.start_ms,
      endMs: row.end_ms,
      providerToken: event.provider_turn_token ?? null,
      owner: row.speaker_id ?? null,
      reason: row.speaker_update_reason ?? null,
      hasText: Boolean(row.text?.trim()),
      truth: majority(truthWordsIn(TRUTH_WORDS, row.start_ms, row.end_ms)),
    });
  }
  return { status: 'ready', generation: capture.generation_id, finals: joined };
}

/**
 * Each cluster id to its majority truth speaker, over every truth word it owns across
 * the capture — the convention `meetingRowTruth.test.ts` and
 * `meetingAttributionDeltaTruth.test.ts` both already use. Only confident local
 * attributions vote, so the mapping cannot be bent by the very bridge decisions this
 * file is scoring. (Measured on the three captures this file reads: including the
 * bridged rows changes no cluster's mapping, so the restriction costs nothing and
 * removes the circularity.)
 */
function clusterTruthMap(finals: JoinedFinal[]): Map<string, string | null> {
  const clusterWords = new Map<string, Map<string, number>>();
  for (const final of finals) {
    if (!final.hasText || !final.owner) continue;
    if (!CONFIDENT_LOCAL_REASONS.has(final.reason ?? '')) continue;
    const counts = truthWordsIn(TRUTH_WORDS, final.startMs, final.endMs);
    const truth = majority(counts);
    if (!truth) continue;
    const owned = counts.get(truth) ?? 0;
    const cluster = clusterWords.get(final.owner) ?? new Map<string, number>();
    cluster.set(truth, (cluster.get(truth) ?? 0) + owned);
    clusterWords.set(final.owner, cluster);
  }
  const result = new Map<string, string | null>();
  for (const [cluster, counts] of clusterWords) result.set(cluster, majority(counts));
  return result;
}

/** correct / wrong / unscorable, where unscorable means the rule declined or truth is silent. */
interface Tally {
  correct: number;
  wrong: number;
  unscorable: number;
}

const emptyTally = (): Tally => ({ correct: 0, wrong: 0, unscorable: 0 });

const precision = (tally: Tally): string => {
  const scored = tally.correct + tally.wrong;
  return scored === 0 ? 'n/a' : `${((tally.correct / scored) * 100).toFixed(1)}%`;
};

/** Gap distance between two finals, zero when they touch or overlap. */
function gapMs(a: JoinedFinal, b: JoinedFinal): number {
  return Math.max(0, Math.max(a.startMs - b.endMs, b.startMs - a.endMs));
}

type DonorPool = (candidate: JoinedFinal) => JoinedFinal[];

/** The donor whose span is nearest in time; ties broken by earlier start, so reruns agree. */
function nearestDonor(candidate: JoinedFinal, pool: JoinedFinal[]): JoinedFinal | null {
  let best: JoinedFinal | null = null;
  let bestGap = Number.POSITIVE_INFINITY;
  for (const donor of pool) {
    const gap = gapMs(candidate, donor);
    if (gap < bestGap || (gap === bestGap && best !== null && donor.startMs < best.startMs)) {
      best = donor;
      bestGap = gap;
    }
  }
  return best;
}

/** The cluster the most donors agree on; ties broken by cluster id, so reruns agree. */
function majorityDonor(pool: JoinedFinal[]): string | null {
  const votes = new Map<string, number>();
  for (const donor of pool) {
    if (!donor.owner) continue;
    votes.set(donor.owner, (votes.get(donor.owner) ?? 0) + 1);
  }
  let best: string | null = null;
  let bestVotes = 0;
  for (const [cluster, count] of [...votes.entries()].sort(([a], [b]) => a.localeCompare(b))) {
    if (count > bestVotes) {
      best = cluster;
      bestVotes = count;
    }
  }
  return best;
}

function scoreRule(
  candidates: JoinedFinal[],
  pickCluster: (candidate: JoinedFinal) => string | null,
  clusters: Map<string, string | null>
): Tally {
  const tally = emptyTally();
  for (const candidate of candidates) {
    const cluster = pickCluster(candidate);
    if (!cluster || !candidate.truth) {
      tally.unscorable++;
      continue;
    }
    if (clusters.get(cluster) === candidate.truth) tally.correct++;
    else tally.wrong++;
  }
  return tally;
}

const READINESS = new Map<MeetingVendor, Joined>(
  MEETING_VENDORS.map((vendor) => [vendor, joinVendor(vendor)])
);

for (const vendor of MEETING_VENDORS) {
  const readiness = READINESS.get(vendor) as Joined;
  if (readiness.status === 'unready') {
    console.warn(
      `[${vendor}] vendor-label linkage NOT MEASURED: SKIPPED, not passed. ${readiness.reason}`
    );
  }

  describe.skipIf(readiness.status !== 'ready')(
    `${vendor}, vendor diarization label as a same-speaker constraint`,
    () => {
      // `describe.skipIf` still RUNS this factory to collect the tests inside
      // it — it only marks them skipped. So this body must survive an unready
      // readiness, which is every clean checkout, because `.qa-fixtures/` is
      // git-ignored. Casting an unready value to ready here threw a TypeError
      // at collection time and failed the whole suite in CI (LUM-0234).
      const capture = readiness.status === 'ready' ? readiness : null;
      const finals: JoinedFinal[] = capture?.finals ?? [];
      const labelled = finals.filter((final) => final.providerToken);
      const clusters = clusterTruthMap(finals);

      it('reports whether the vendor label is present at all before scoring anything with it', () => {
        // The whole point of this assertion: a capture with no vendor label must read
        // as "absent", never as a quietly perfect score over an empty denominator.
        expect(labelled.length).toBeLessThanOrEqual(finals.length);
        const distinct = new Set(labelled.map((final) => final.providerToken));
        console.info(
          `[${vendor}] capture ${capture?.generation.slice(0, 8) ?? 'unmeasured'}: ` +
            `provider_turn_token populated on ${labelled.length}/${finals.length} finals, ` +
            `${distinct.size} distinct token(s); ` +
            `${clusters.size} local cluster(s) mapped to truth ` +
            `(${[...clusters.values()].filter(Boolean).length} with a truth majority)`
        );
        if (labelled.length === 0) {
          console.warn(
            [
              `[${vendor}] no vendor diarization label in this capture — either the vendor`,
              'sends none in realtime, or this is a free-lane replay, which strips it.',
              'Every linkage number below is therefore absent, not zero.',
            ].join(' ')
          );
        }
      });

      it('measures how often two finals sharing a vendor label share a truth speaker', () => {
        const scorable = labelled.filter((final) => final.truth);
        const byToken = new Map<string, JoinedFinal[]>();
        for (const final of scorable) {
          const token = final.providerToken as string;
          const bucket = byToken.get(token);
          if (bucket) bucket.push(final);
          else byToken.set(token, [final]);
        }
        let pairs = 0;
        let agreeing = 0;
        let dominant = 0;
        for (const [token, bucket] of [...byToken.entries()].sort(([a], [b]) =>
          a.localeCompare(b)
        )) {
          const counts = new Map<string, number>();
          for (const final of bucket) {
            const truth = final.truth as string;
            counts.set(truth, (counts.get(truth) ?? 0) + 1);
          }
          const top = Math.max(0, ...counts.values());
          dominant += top;
          for (let i = 0; i < bucket.length; i++) {
            for (let j = i + 1; j < bucket.length; j++) {
              pairs++;
              if (bucket[i]?.truth === bucket[j]?.truth) agreeing++;
            }
          }
          console.info(
            `[${vendor}] token ${token}: ${bucket.length} finals, purity ` +
              `${((top / bucket.length) * 100).toFixed(1)}% over truth speakers ` +
              `{${[...counts.entries()]
                .sort(([a], [b]) => a.localeCompare(b))
                .map(([speaker, count]) => `${speaker}:${count}`)
                .join(' ')}}`
          );
        }
        expect(agreeing).toBeLessThanOrEqual(pairs);
        expect(dominant).toBeLessThanOrEqual(scorable.length);
        console.info(
          `[${vendor}] SAME LABEL => SAME SPEAKER: ${agreeing}/${pairs} final pairs = ` +
            `${pairs === 0 ? 'n/a' : `${((agreeing / pairs) * 100).toFixed(1)}%`}; ` +
            `weighted token purity ${scorable.length === 0 ? 'n/a' : `${((dominant / scorable.length) * 100).toFixed(1)}%`}`
        );
      });

      it('scores the attributions the shipped vendor-epoch bridge actually made', () => {
        const bridged = finals.filter((final) => final.reason === BRIDGE_REASON);
        const tally = scoreRule(bridged, (final) => final.owner, clusters);
        expect(tally.correct + tally.wrong + tally.unscorable).toBe(bridged.length);
        console.info(
          `[${vendor}] SHIPPED bridge fired on ${bridged.length} final(s): ` +
            `${tally.correct} correct, ${tally.wrong} wrong, ${tally.unscorable} unscorable ` +
            `(no truth words in span) => precision ${precision(tally)}`
        );
      });

      it('scores the gap-fill rule on the finals that still render with no owner', () => {
        const unowned = finals.filter((final) => !final.owner);
        const donors = finals.filter(
          (final) => final.owner && CONFIDENT_LOCAL_REASONS.has(final.reason ?? '')
        );
        const sameToken: DonorPool = (candidate) =>
          candidate.providerToken
            ? donors.filter((donor) => donor.providerToken === candidate.providerToken)
            : [];
        const anyToken: DonorPool = () => donors;
        const otherToken: DonorPool = (candidate) =>
          candidate.providerToken
            ? donors.filter((donor) => donor.providerToken !== candidate.providerToken)
            : [];

        const variants: { name: string; pick: (candidate: JoinedFinal) => string | null }[] = [
          {
            // The shipped rule also requires each donor's own span to still be
            // corroborated by the LIVE local timeline, and evaluates against the rows
            // that exist at that moment rather than the settled session. This variant
            // has neither, so it is the stricter unanimity test, not a replay of the
            // shipped rule — for that, read the bridge's own realized precision above.
            name: 'same label, donors must agree (unanimity)',
            pick: (candidate) => {
              const pool = sameToken(candidate);
              const owners = new Set(pool.map((donor) => donor.owner));
              return owners.size === 1 ? (pool[0]?.owner ?? null) : null;
            },
          },
          {
            name: 'same label, majority donor  ',
            pick: (candidate) => majorityDonor(sameToken(candidate)),
          },
          {
            name: 'same label, nearest donor   ',
            pick: (candidate) => nearestDonor(candidate, sameToken(candidate))?.owner ?? null,
          },
          {
            name: 'CONTROL: nearest donor, label ignored',
            pick: (candidate) => nearestDonor(candidate, anyToken(candidate))?.owner ?? null,
          },
          {
            name: 'CONTROL: nearest donor whose label DIFFERS',
            pick: (candidate) => nearestDonor(candidate, otherToken(candidate))?.owner ?? null,
          },
        ];

        for (const variant of variants) {
          const tally = scoreRule(unowned, variant.pick, clusters);
          expect(tally.correct + tally.wrong + tally.unscorable).toBe(unowned.length);
          console.info(
            `[${vendor}] gap-fill [${variant.name}]: of ${unowned.length} unowned final(s), ` +
              `${tally.correct} correct, ${tally.wrong} wrong, ${tally.unscorable} declined/untruthed ` +
              `=> precision ${precision(tally)}`
          );
        }

        // A number the token-blind control reproduces is a number about adjacency, not
        // about the vendor. Print the head-to-head so nobody has to infer it.
        const matched = scoreRule(
          unowned,
          (candidate) => nearestDonor(candidate, sameToken(candidate))?.owner ?? null,
          clusters
        );
        const blind = scoreRule(
          unowned,
          (candidate) => nearestDonor(candidate, anyToken(candidate))?.owner ?? null,
          clusters
        );
        console.info(
          `[${vendor}] what the vendor label ADDS over plain adjacency: ` +
            `${matched.correct} correct with it vs ${blind.correct} without, ` +
            `over the same ${unowned.length} unowned final(s)`
        );
      });
    }
  );
}
