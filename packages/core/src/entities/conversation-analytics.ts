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
