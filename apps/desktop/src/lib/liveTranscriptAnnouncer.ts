/**
 * What a screen reader is told while the live transcript is running (LUM-0164,
 * WCAG 4.1.3 Status Messages).
 *
 * ## Why this is a state machine and not `aria-live` on the transcript list
 *
 * Measured on the owner's real corpus — 90,423 committed-line inter-arrival
 * samples across 185 live meetings (method and full distribution in
 * `docs/project/handoffs/session8/W38-a11y-interaction.md` §1):
 *
 * - The median gap between committed transcript segments is **380 ms**, and
 *   57.8% of all gaps fall in 0.25–0.5 s. Median meeting: 95.5 segments/min;
 *   worst 60 s window in the corpus: 145.
 * - 90.7% of those segments are ≤3 words and the **median segment is 1 word**,
 *   because `groupIntoSentences` merges a median of **10.8 segments** into one
 *   rendered row before that row is finished. Every one of those merges is a
 *   text mutation inside a node that is already on screen, and `aria-live`'s
 *   default `aria-relevant="additions text"` announces those too. So an
 *   `aria-live` attribute on the transcript container produces the 145/min
 *   figure, not the 6.4 new-rows/min one.
 * - At 200 wpm plus per-utterance turnaround, a per-segment polite region needs
 *   **more speech-seconds than the meeting has elapsed seconds in 86 of 141
 *   meetings**. The queue can never drain, and it is the *same* queue every
 *   other announcement in the app shares — so a capture failure would end up
 *   behind an unbounded backlog of single words. That is the concrete form of
 *   "flooding is worse than silence".
 *
 * Announcing content was therefore ruled out on arithmetic, not taste. What
 * ships is **state transitions plus a backing-off progress milestone**, whose
 * cost is bounded by construction rather than by an assumed rate: measured over
 * the same 185 meetings this emits **p50 3, p90 5, max 7 announcements for a
 * whole meeting**, independent of how fast the vendor segments.
 *
 * ## Honesty rules this module holds itself to
 *
 * - It never says "listening", "live", or anything implying the capture stream
 *   is healthy. It has no capture-health input and must not imply one. Stream
 *   health belongs to the capture-status surface.
 * - It never names a speaker. LUM-0161 measures short-row attribution at
 *   0–20% correct, and the rendered-row word-count p10/p25 is 1–2 words — i.e.
 *   exactly that population. A spoken "Speaker 2" would make the screen reader
 *   the most confidently wrong surface in the product.
 * - A milestone that finds no new rows says so, rather than implying progress.
 *   That branch fired **0 times across all 185 meetings**, so it is an anomaly
 *   signal with a measured zero false-positive rate on real data — not a
 *   text-absence stall heuristic, which would fire on ordinary silence.
 */

/**
 * Elapsed-time marks, from the first evidence of transcript, at which a single
 * progress line is announced. Backing off rather than periodic is deliberate:
 * a fixed 30 s heartbeat is only 2/min but costs 120 announcements over an hour
 * of meeting while carrying no new information.
 *
 * Sized against the measured meeting-duration distribution (p50 2.3 min,
 * p90 18.8 min, p99 56.2 min, max 135.6 min; 0.5% exceed an hour), so the
 * common meeting gets one or two of these and the longest gets six.
 */
export const LIVE_ANNOUNCE_MILESTONES_MS: readonly number[] = [
  60_000, 300_000, 900_000, 1_800_000, 3_600_000,
];

/** After the last fixed milestone, repeat at most once an hour. */
export const LIVE_ANNOUNCE_REPEAT_MS = 3_600_000;

export interface LiveAnnouncerState {
  /** True once the session's first transcript evidence has been announced. */
  started: boolean;
  /** Elapsed ms of the most recent milestone announced; -1 before any. */
  lastMilestoneMs: number;
  /** Row count observed at the previous milestone, to detect a stalled transcript. */
  rowCountAtLastMilestone: number;
  /** Timestamp of the first evidence, so elapsed time is measured from a real event. */
  firstEvidenceAtMs: number | null;
  /** True once the end-of-capture line has been announced, so it fires once. */
  ended: boolean;
}

export const INITIAL_LIVE_ANNOUNCER_STATE: LiveAnnouncerState = {
  started: false,
  lastMilestoneMs: -1,
  rowCountAtLastMilestone: 0,
  firstEvidenceAtMs: null,
  ended: false,
};

export interface LiveAnnouncerInput {
  /** The surface is following an in-progress recording. */
  isLive: boolean;
  /**
   * Any evidence that transcript exists for this session — a committed row or
   * an in-flight partial. The partial is included deliberately: it is the
   * earliest honest proof the pipeline produced something, and the measured
   * median wait for the first *committed* line is 7.1 s (p90 17.1 s, max 98.4 s).
   */
  hasEvidence: boolean;
  /** Rendered rows (speaker turns), not raw segments. */
  rowCount: number;
  /** `Date.now()`-scale clock, injected so this stays pure and testable. */
  nowMs: number;
}

export interface LiveAnnouncerResult {
  /** Text to place in the live region, or null to leave it untouched. */
  message: string | null;
  state: LiveAnnouncerState;
}

function plural(n: number, one: string, many: string): string {
  return `${n} ${n === 1 ? one : many}`;
}

function describeInterval(ms: number): string {
  if (ms < 60_000) return `${Math.round(ms / 1000)} seconds`;
  const minutes = Math.round(ms / 60_000);
  return plural(minutes, 'minute', 'minutes');
}

/** Next milestone due strictly after `lastMilestoneMs`, or null while none is due. */
function dueMilestone(elapsedMs: number, lastMilestoneMs: number): number | null {
  for (const mark of LIVE_ANNOUNCE_MILESTONES_MS) {
    if (elapsedMs >= mark && mark > lastMilestoneMs) return mark;
  }
  const last = LIVE_ANNOUNCE_MILESTONES_MS[LIVE_ANNOUNCE_MILESTONES_MS.length - 1] ?? 0;
  if (elapsedMs < last) return null;
  const repeats = Math.floor((elapsedMs - last) / LIVE_ANNOUNCE_REPEAT_MS);
  if (repeats <= 0) return null;
  const mark = last + repeats * LIVE_ANNOUNCE_REPEAT_MS;
  return mark > lastMilestoneMs ? mark : null;
}

/**
 * Pure transition function. Call on every render of the live transcript; it
 * returns a message only at a genuine transition, so calling it at 10 Hz costs
 * nothing.
 */
export function nextLiveTranscriptAnnouncement(
  input: LiveAnnouncerInput,
  state: LiveAnnouncerState
): LiveAnnouncerResult {
  const { isLive, hasEvidence, rowCount, nowMs } = input;

  // Capture finished. Report what was captured — a count is a fact; "saved" or
  // "complete" would not be, since persistence is a separate step this module
  // cannot observe.
  if (!isLive) {
    if (state.started && !state.ended) {
      return {
        message: `Live transcript ended. ${plural(rowCount, 'line', 'lines')}.`,
        state: { ...state, ended: true },
      };
    }
    // A fresh live session after a completed one starts from zero.
    return state.started || state.ended
      ? { message: null, state: INITIAL_LIVE_ANNOUNCER_STATE }
      : { message: null, state };
  }

  if (!state.started) {
    // Deliberately silent until there is evidence. Announcing at the moment the
    // user pressed record would be announcing an intention, not a fact, and the
    // measured median gap to first evidence is seconds long.
    if (!hasEvidence) return { message: null, state };
    return {
      message: 'Live transcript started.',
      state: {
        ...INITIAL_LIVE_ANNOUNCER_STATE,
        started: true,
        firstEvidenceAtMs: nowMs,
        rowCountAtLastMilestone: rowCount,
      },
    };
  }

  const firstAt = state.firstEvidenceAtMs;
  if (firstAt == null) return { message: null, state };
  const elapsed = nowMs - firstAt;
  const mark = dueMilestone(elapsed, state.lastMilestoneMs);
  if (mark == null) return { message: null, state };

  const grew = rowCount > state.rowCountAtLastMilestone;
  const sinceLast = state.lastMilestoneMs < 0 ? mark : mark - state.lastMilestoneMs;
  const message = grew
    ? `Live transcript, ${plural(rowCount, 'line', 'lines')}.`
    : `Live transcript: no new lines in the last ${describeInterval(sinceLast)}.`;

  return {
    message,
    state: { ...state, lastMilestoneMs: mark, rowCountAtLastMilestone: rowCount },
  };
}

/**
 * The on-demand status string. This is what a screen-reader user hears when
 * they *navigate to* the transcript's status chip, and it is never announced —
 * pushing a count on a timer is the flooding failure in miniature. It is the
 * answer to "is this still working?" delivered when asked.
 */
export function liveTranscriptStatusLabel(rowCount: number, isLive: boolean): string {
  if (!isLive) return plural(rowCount, 'line', 'lines');
  return rowCount === 0
    ? 'Live transcript, no lines yet'
    : `Live transcript, ${plural(rowCount, 'line', 'lines')}`;
}
