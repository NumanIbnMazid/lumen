/**
 * The single turn-boundary rule (LUM-0191).
 *
 * Two places have to answer the same question — "does this speech open a new
 * transcript row?" — the live caption tail while words are still in flight, and
 * the final grouping once the provider commits them. They used to answer it with
 * two different rules. Whenever the answers differed, a phrase appeared at the
 * end of one line and then moved onto a line of its own (or back again) the
 * moment its final landed. That is the reflow that makes a live transcript hard
 * to read.
 *
 * This module owns the rule so neither side can drift. It deliberately depends
 * on nothing else: `transcript.ts` and `transcriptTailView.ts` already reference
 * each other, and a shared leaf keeps that from becoming a cycle.
 */

/** Pause after which the same speaker resuming starts a new row. */
export const LIVE_TURN_PAUSE_MS = 1_500;

/** A long finished paragraph splits here so live rows stay readable. */
export const LIVE_TURN_MAX_CHARS = 360;

/** Trailing sentence punctuation — a row is "complete" once it ends on one. */
export const SENTENCE_END = /[.!?](?:["'”’])?\s*$/;

/** The parts of an existing row the boundary rule reads. */
export interface TurnBoundaryRow {
  speakerId: string | null;
  endMs: number;
  text: string;
  isComplete: boolean;
}

/**
 * True when `speakerId` speaking from `startMs` opens a new row rather than
 * extending `current`.
 *
 * A new row starts when the speaker changes, when the same speaker resumes
 * after a real pause, or when a long paragraph has reached a natural
 * punctuation boundary.
 */
export function opensNewTurn(
  current: TurnBoundaryRow | null,
  speakerId: string | null,
  startMs: number
): boolean {
  if (!current || current.speakerId !== speakerId) return true;
  if (startMs > current.endMs && startMs - current.endMs > LIVE_TURN_PAUSE_MS) return true;
  return current.text.length >= LIVE_TURN_MAX_CHARS && current.isComplete;
}
