// @lumen/core — conversation analytics (LUM-0052). Pure computation over
// diarized transcript turns: talk-time share, longest monologue, question and
// interruption counts. No I/O, no framework deps.
//
// Trustworthy because Lumen's speakers are acoustically corrected — honest
// talk-time follows the corrected attribution, not the vendor's raw labels.
// Metrics recompute whenever a speaker correction changes attribution (the
// differentiator vs Fireflies / tl;dv / Fathom).

/** One attributed transcript turn. `speakerId` is the corrected local cluster id. */
export interface ConversationTurn {
  readonly speakerId: string;
  readonly startMs: number;
  readonly endMs: number;
  readonly text: string;
}

export interface SpeakerStat {
  readonly speakerId: string;
  /** Sum of this speaker's turn durations (ms). */
  readonly talkTimeMs: number;
  /** Fraction of total talk time, 0..1. 0 when nobody spoke. */
  readonly talkTimeShare: number;
  readonly turnCount: number;
  /** Longest continuous span of consecutive same-speaker turns (ms). */
  readonly longestMonologueMs: number;
  /** Number of `?` in this speaker's text. */
  readonly questionCount: number;
  readonly wordCount: number;
  /** Times this speaker started talking before a different speaker had finished. */
  readonly interruptionsMade: number;
}

export interface ConversationAnalytics {
  /** Sum of all turn durations; may exceed wall-clock when turns overlap. */
  readonly totalTalkTimeMs: number;
  readonly speakerCount: number;
  /** Speakers sorted by talk time desc, then id asc (stable). */
  readonly speakers: readonly SpeakerStat[];
  /** Total turns that began before the prior different speaker had finished. */
  readonly interruptionCount: number;
}

function turnDurationMs(t: ConversationTurn): number {
  return Math.max(0, t.endMs - t.startMs);
}

function countQuestions(text: string): number {
  const m = text.match(/\?/g);
  return m ? m.length : 0;
}

function countWords(text: string): number {
  const t = text.trim();
  return t === '' ? 0 : t.split(/\s+/).length;
}

interface Bucket {
  talkTimeMs: number;
  turnCount: number;
  questionCount: number;
  wordCount: number;
  longestMonologueMs: number;
  interruptionsMade: number;
}

/**
 * Compute per-meeting conversation analytics from attributed turns.
 *
 * Robust to unsorted input (sorted by start), overlapping turns (talk-time
 * sums; overlap drives interruptions), degenerate turns (`endMs <= startMs` →
 * zero duration), and turns with an empty `speakerId` (dropped). An empty
 * meeting yields all-zero metrics.
 */
export function computeConversationAnalytics(
  turns: readonly ConversationTurn[]
): ConversationAnalytics {
  const ordered = turns
    .filter((t) => typeof t.speakerId === 'string' && t.speakerId !== '')
    .slice()
    .sort((a, b) => a.startMs - b.startMs);

  const perSpeaker = new Map<string, Bucket>();
  const bucket = (id: string): Bucket => {
    let b = perSpeaker.get(id);
    if (!b) {
      b = {
        talkTimeMs: 0,
        turnCount: 0,
        questionCount: 0,
        wordCount: 0,
        longestMonologueMs: 0,
        interruptionsMade: 0,
      };
      perSpeaker.set(id, b);
    }
    return b;
  };

  // Monologue = consecutive same-speaker turns merged into one span.
  let blockSpeaker: string | null = null;
  let blockStart = 0;
  let blockEnd = 0;
  const flushBlock = () => {
    if (blockSpeaker !== null) {
      const span = Math.max(0, blockEnd - blockStart);
      const b = bucket(blockSpeaker);
      if (span > b.longestMonologueMs) b.longestMonologueMs = span;
    }
  };

  let interruptionCount = 0;
  let prevSpeaker: string | null = null;
  let prevEnd = 0;

  for (const t of ordered) {
    const b = bucket(t.speakerId);
    b.talkTimeMs += turnDurationMs(t);
    b.turnCount += 1;
    b.questionCount += countQuestions(t.text);
    b.wordCount += countWords(t.text);

    // Interruption: this turn starts before the immediately-prior (different)
    // speaker's turn had ended.
    if (prevSpeaker !== null && t.speakerId !== prevSpeaker && t.startMs < prevEnd) {
      interruptionCount += 1;
      b.interruptionsMade += 1;
    }

    if (blockSpeaker === t.speakerId) {
      blockEnd = Math.max(blockEnd, t.endMs);
    } else {
      flushBlock();
      blockSpeaker = t.speakerId;
      blockStart = t.startMs;
      blockEnd = t.endMs;
    }

    prevSpeaker = t.speakerId;
    prevEnd = t.endMs;
  }
  flushBlock();

  let totalTalkTimeMs = 0;
  for (const b of perSpeaker.values()) totalTalkTimeMs += b.talkTimeMs;

  const speakers: SpeakerStat[] = [...perSpeaker.entries()]
    .map(([speakerId, b]) => ({
      speakerId,
      talkTimeMs: b.talkTimeMs,
      talkTimeShare: totalTalkTimeMs === 0 ? 0 : b.talkTimeMs / totalTalkTimeMs,
      turnCount: b.turnCount,
      longestMonologueMs: b.longestMonologueMs,
      questionCount: b.questionCount,
      wordCount: b.wordCount,
      interruptionsMade: b.interruptionsMade,
    }))
    .sort((a, b) => b.talkTimeMs - a.talkTimeMs || a.speakerId.localeCompare(b.speakerId));

  return {
    totalTalkTimeMs,
    speakerCount: speakers.length,
    speakers,
    interruptionCount,
  };
}

// ---------------------------------------------------------------------------
// Recompute-on-correction (LUM-0052). When a speaker correction re-attributes
// turns — merging two clusters that are really the same person, or renaming a
// cluster to a named identity — analytics must recompute so talk-time, monologue
// spans, and interruptions reflect the corrected attribution. This is the
// differentiator: honest metrics follow the corrected speaker, not raw labels.

/**
 * A speaker correction map: `oldSpeakerId → newSpeakerId`. Two old ids mapping
 * to the same new id merge into one speaker. Chains resolve transitively
 * (`a→b`, `b→c` ⇒ `a` becomes `c`). Identity entries (`x→x`), empty targets,
 * and cycles are handled safely.
 */
export type SpeakerCorrections = Readonly<Record<string, string>>;

/**
 * Resolve a `speakerId` to its final id by following the correction chain, with
 * a visited-set cycle guard. On a cycle, every member resolves to the same
 * canonical id (the lexicographically smallest in the cycle) so the merge is
 * deterministic and never loops.
 */
export function resolveCorrectedSpeakerId(
  speakerId: string,
  corrections: SpeakerCorrections
): string {
  if (typeof speakerId !== 'string' || speakerId === '') return speakerId;
  let cur = speakerId;
  const seen = new Set<string>([cur]);
  while (Object.prototype.hasOwnProperty.call(corrections, cur)) {
    const next = corrections[cur];
    if (typeof next !== 'string' || next === '' || next === cur) break;
    if (seen.has(next)) {
      // Cycle: collapse to the smallest id among all members (canonical rep).
      let min = next;
      for (const id of seen) if (id.localeCompare(min) < 0) min = id;
      return min;
    }
    seen.add(next);
    cur = next;
  }
  return cur;
}

/**
 * Re-attribute turns through a correction map. Pure: returns a new array and
 * only clones the turns whose speaker actually changed (empty-speaker turns are
 * preserved unchanged and dropped downstream by `computeConversationAnalytics`).
 */
export function applySpeakerCorrections(
  turns: readonly ConversationTurn[],
  corrections: SpeakerCorrections
): ConversationTurn[] {
  return turns.map((t) => {
    const corrected = resolveCorrectedSpeakerId(t.speakerId, corrections);
    return corrected === t.speakerId ? t : { ...t, speakerId: corrected };
  });
}

/**
 * Recompute conversation analytics after speaker corrections change attribution
 * — `computeConversationAnalytics` over the re-attributed turns. Talk-time
 * shares still sum to ≤ 1; merged speakers' consecutive turns become one
 * monologue and interruptions between them disappear.
 */
export function recomputeAnalyticsAfterCorrection(
  turns: readonly ConversationTurn[],
  corrections: SpeakerCorrections
): ConversationAnalytics {
  return computeConversationAnalytics(applySpeakerCorrections(turns, corrections));
}

// ---------------------------------------------------------------------------
// Team roll-up (LUM-0052). Aggregate per-speaker analytics across a set of
// meetings for team trend dashboards (Fireflies / Fathom parity) — e.g. total
// talk-time per person across the week, how many meetings they appeared in, and
// their share of the team's talk time. Pure: computed from each meeting's turns.

/** One meeting's attributed turns, keyed for meeting-count aggregation. */
export interface MeetingTurns {
  readonly meetingId: string;
  readonly turns: readonly ConversationTurn[];
}

export interface SpeakerRollupStat {
  readonly speakerId: string;
  /** Talk time summed across all meetings (ms). */
  readonly talkTimeMs: number;
  /** Fraction of the team's total talk time, 0..1. */
  readonly talkTimeShare: number;
  readonly turnCount: number;
  readonly questionCount: number;
  readonly wordCount: number;
  readonly interruptionsMade: number;
  /** Distinct meetings this speaker was attributed in. */
  readonly meetingCount: number;
  /** Longest single-meeting monologue across all meetings (ms). */
  readonly longestMonologueMs: number;
}

export interface TeamAnalyticsRollup {
  /** Meetings that contributed at least one attributed turn. */
  readonly meetingCount: number;
  readonly totalTalkTimeMs: number;
  readonly speakerCount: number;
  /** Speakers sorted by talk time desc, then id asc (stable). */
  readonly speakers: readonly SpeakerRollupStat[];
}

interface RollupBucket {
  talkTimeMs: number;
  turnCount: number;
  questionCount: number;
  wordCount: number;
  interruptionsMade: number;
  meetingCount: number;
  longestMonologueMs: number;
}

/**
 * Aggregate per-speaker analytics across meetings. Each meeting is scored with
 * `computeConversationAnalytics`, then summed per speaker; `talkTimeShare` is
 * relative to the team total, `meetingCount` counts distinct meetings a speaker
 * appeared in, and `longestMonologueMs` is the max across meetings. Meetings
 * with no attributed talk don't count toward `meetingCount`. Empty input yields
 * all-zero metrics.
 */
export function computeTeamRollup(meetings: readonly MeetingTurns[]): TeamAnalyticsRollup {
  const perSpeaker = new Map<string, RollupBucket>();
  const bucket = (id: string): RollupBucket => {
    let b = perSpeaker.get(id);
    if (!b) {
      b = {
        talkTimeMs: 0,
        turnCount: 0,
        questionCount: 0,
        wordCount: 0,
        interruptionsMade: 0,
        meetingCount: 0,
        longestMonologueMs: 0,
      };
      perSpeaker.set(id, b);
    }
    return b;
  };

  let contributingMeetings = 0;
  for (const meeting of meetings) {
    const analytics = computeConversationAnalytics(meeting.turns);
    if (analytics.speakers.length > 0) contributingMeetings += 1;
    for (const s of analytics.speakers) {
      const b = bucket(s.speakerId);
      b.talkTimeMs += s.talkTimeMs;
      b.turnCount += s.turnCount;
      b.questionCount += s.questionCount;
      b.wordCount += s.wordCount;
      b.interruptionsMade += s.interruptionsMade;
      b.meetingCount += 1;
      if (s.longestMonologueMs > b.longestMonologueMs) {
        b.longestMonologueMs = s.longestMonologueMs;
      }
    }
  }

  let totalTalkTimeMs = 0;
  for (const b of perSpeaker.values()) totalTalkTimeMs += b.talkTimeMs;

  const speakers: SpeakerRollupStat[] = [...perSpeaker.entries()]
    .map(([speakerId, b]) => ({
      speakerId,
      talkTimeMs: b.talkTimeMs,
      talkTimeShare: totalTalkTimeMs === 0 ? 0 : b.talkTimeMs / totalTalkTimeMs,
      turnCount: b.turnCount,
      questionCount: b.questionCount,
      wordCount: b.wordCount,
      interruptionsMade: b.interruptionsMade,
      meetingCount: b.meetingCount,
      longestMonologueMs: b.longestMonologueMs,
    }))
    .sort((a, b) => b.talkTimeMs - a.talkTimeMs || a.speakerId.localeCompare(b.speakerId));

  return {
    meetingCount: contributingMeetings,
    totalTalkTimeMs,
    speakerCount: speakers.length,
    speakers,
  };
}
