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

/**
 * Break one segment's text into rows at sentence boundaries when it is too long
 * to read as one (LUM-0203).
 *
 * {@link opensNewTurn} can only split *between* segments, which is enough for a
 * vendor that commits often. ElevenLabs commits on detected pauses: measured, it
 * sent 20 partials and a single final over 20 s of speech, so twenty seconds
 * arrived as one segment and rendered as one wall of text. The character limit
 * could not help — it fires only when the current row is complete, and a row
 * that is still growing never is.
 *
 * Splits only at terminal punctuation. A stretch of speech the recogniser never
 * punctuated is returned whole: an over-long row is worse than a readable one,
 * and a row starting mid-clause is worse than both.
 */
export function splitOverlongTurnText(text: string): string[] {
  if (text.length <= LIVE_TURN_MAX_CHARS) return [text];

  const rows: string[] = [];
  let rest = text;

  while (rest.length > LIVE_TURN_MAX_CHARS) {
    // The last sentence end at or before the limit, so a row is never cut mid
    // clause and never grows past the limit when it did not have to.
    const window = rest.slice(0, LIVE_TURN_MAX_CHARS);
    const cut = lastSentenceEnd(window);
    if (cut <= 0) break;
    rows.push(rest.slice(0, cut).trim());
    rest = rest.slice(cut).trimStart();
  }

  if (rest.length > 0) rows.push(rest);
  return rows.length > 0 ? rows : [text];
}

/** Index just past the last terminal punctuation in `text`, or 0 if there is none. */
function lastSentenceEnd(text: string): number {
  for (let index = text.length - 1; index >= 0; index--) {
    const character = text[index];
    if (character !== '.' && character !== '!' && character !== '?') continue;
    // Keep a closing quote with the sentence it ends.
    let end = index + 1;
    const next = text[end];
    if (next === '"' || next === "'" || next === '”' || next === '’') end++;
    return end;
  }
  return 0;
}
