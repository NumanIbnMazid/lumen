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

/**
 * Retained for callers that still reason about turn gaps; no longer ends a row.
 *
 * It used to: the same speaker resuming after 1.5 s started a new row. Real
 * speech crosses that constantly mid-thought, so a single monologue shattered
 * into rows that each repeated the speaker's name (LUM-0207).
 */
export const LIVE_TURN_PAUSE_MS = 1_500;

/**
 * Retained for callers that reason about row length; no longer ends a turn.
 *
 * A long turn splits here so live rows stay readable.
 *
 * 200 characters is roughly one to two sentences, or about seven seconds of
 * speech. The previous 360 was introduced as a round number alongside
 * {@link LIVE_TURN_PAUSE_MS} and never tuned; measured against 20 s of real
 * vendor output — 345 characters, three sentences — it produced a single row,
 * which is the "appears as bulk, hard to follow" the owner reported. At 200 the
 * same passage is three rows, one per sentence.
 *
 * Shorter rows do not mean more movement: a break is sticky once drawn
 * (LUM-0202) and rows only ever end on sentence boundaries, so this chunks the
 * paragraph without adding churn.
 */
export const LIVE_TURN_MAX_CHARS = 200;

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
  if (!current) return true;
  // An unattributed segment continues whatever turn is open. It is not evidence
  // of a new speaker, only of attribution not having caught up — which on this
  // engine is the first second or two of every turn. Treating it as a speaker
  // change is what put live words under "Unknown speaker" and then moved them
  // into the line above, reported four times (LUM-0205).
  //
  // Both halves of the caption path use this rule, so the live view and the
  // committed transcript place the words identically and nothing moves. The
  // cost, chosen deliberately: those words sit under the current speaker's name
  // before anyone knows they are theirs, marked provisional rather than
  // asserted. Movement now happens only when attribution resolves to a
  // *different* speaker — once, at a boundary a reader can follow.
  if (speakerId !== null && current.speakerId !== speakerId) return true;
  // Neither a pause nor length ends a turn any more. A turn is one person
  // talking, and it ends when somebody else starts.
  //
  // Both used to end one, and both produced the same complaint. A 1.5 s pause
  // is crossed constantly mid-thought, so one monologue became several rows
  // each repeating the speaker's name. Length then did the same thing more
  // slowly: "same speaker continuous transcription showing in different lines
  // or sections, instead of one paragraph" (LUM-0207).
  //
  // The length limit was lowered from 360 to 200 for the opposite complaint —
  // one vendor rendering twenty seconds as a wall of text — and that was really
  // about a vendor which commits once at the end, not about paragraph length.
  // Splitting somebody's turn was the wrong lever for it.
  return false;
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
    // Prefer the last sentence end at or before the limit, so a row is never
    // cut mid-clause and never grows past the limit when it did not have to.
    //
    // When a single sentence is itself longer than the limit there is nothing
    // at or before it, and giving up there abandons the whole split: measured,
    // a 345-character passage produced one row at a 120-character limit and
    // three at 160, because the first sentence ended at 134. Falling forward to
    // the next boundary keeps rows near the limit instead.
    const cut =
      lastSentenceEnd(rest.slice(0, LIVE_TURN_MAX_CHARS)) ||
      firstSentenceEnd(rest, LIVE_TURN_MAX_CHARS);
    if (cut <= 0 || cut >= rest.length) break;
    rows.push(rest.slice(0, cut).trim());
    rest = rest.slice(cut).trimStart();
  }

  if (rest.length > 0) rows.push(rest);
  return rows.length > 0 ? rows : [text];
}

/** Index just past the first terminal punctuation at or after `from`, or 0 if there is none. */
function firstSentenceEnd(text: string, from: number): number {
  for (let index = Math.max(0, from); index < text.length; index++) {
    const character = text[index];
    if (character !== '.' && character !== '!' && character !== '?') continue;
    let end = index + 1;
    const next = text[end];
    if (next === '"' || next === "'" || next === '\u201d' || next === '\u2019') end++;
    return end;
  }
  return 0;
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
