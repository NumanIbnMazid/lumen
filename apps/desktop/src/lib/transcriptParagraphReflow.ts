import {
  type TranscriptParagraphLineViewModel,
  transcriptParagraphLineDomId,
} from './transcriptParagraphs.js';
import { hasUniformKnownSpeaker, isAwaitingSpeaker } from './transcriptReading.js';
import { splitOverlongTurnText } from './transcriptTurns.js';

/**
 * One rendered row inside a paragraph after sentence-aligned re-flow (LUM-0233).
 *
 * Measured on the production grouping path, 85-87% of the line breaks inside
 * one speaker's paragraph fell mid-sentence (`turnKey`-per-line rendering
 * reproduces every boundary the live turn ledger draws, and the ledger errs
 * toward splitting on purpose — see `transcriptTurns.ts`). A display line
 * repairs that at render time only: it may **merge** several immutable turns
 * whose internal boundary was mid-sentence into one printed line, or **split**
 * a single long turn's text into several printed lines at sentence ends. It
 * never does both by inventing a boundary that was not already either a turn
 * boundary or a sentence end, and it never edits `sentence.text` itself — every
 * covered turn is still available, unmodified, on `lines`.
 */
export interface TranscriptParagraphDisplayLine {
  /** Stable across regroups: the first covered turn's own line key, suffixed
   *  only when a single group prints as more than one row (a split). */
  readonly key: string;
  readonly domId: string;
  /** The first covered turn's position in the overall projected transcript. */
  readonly sourceIndex: number;
  /** Text to print for this row — a merge join or one split slice. Reading
   *  order only; the underlying turns' own `sentence.text` is untouched. */
  readonly text: string;
  /** Every immutable turn this row's text was drawn from, in order. A
   *  correction on this row must act on every one of them, not just the
   *  first — length > 1 exactly when this row is a merge. */
  readonly lines: readonly TranscriptParagraphLineViewModel[];
  /** True on the first printed row of its group — meta (time, correction,
   *  clip export, heal state) belongs there and nowhere else, so one merged
   *  or split turn does not grow duplicate controls. */
  readonly isFirstChunkOfGroup: boolean;
  /** True on the last printed row of its group — completeness (and so the
   *  in-progress cursor) belongs there, because only the group's last turn
   *  can still be waiting on more words. */
  readonly isFinalChunkOfGroup: boolean;
}

function joinGroupText(group: readonly TranscriptParagraphLineViewModel[]): string {
  return group
    .map((line) => (line.sentence.text ?? '').trim())
    .filter((text) => text.length > 0)
    .join(' ');
}

function chunkKey(groupFirstKey: string, chunkIndex: number, chunkCount: number): string {
  return chunkCount === 1 ? groupFirstKey : `${groupFirstKey}::part-${chunkIndex}`;
}

function reflowGroup(
  group: readonly TranscriptParagraphLineViewModel[]
): TranscriptParagraphDisplayLine[] {
  const first = group[0];
  if (!first) return [];
  const text = group.length === 1 ? first.sentence.text : joinGroupText(group);
  // Cuts only at terminal punctuation and returns the text whole when there is
  // nowhere honest to cut (`transcriptTurns.ts:502`) — the same rule already
  // used for the playback chapter strip, reused rather than reimplemented.
  const chunks = group.some((line) => line.sentence.ownershipSpans)
    ? [text]
    : splitOverlongTurnText(text);
  const usableChunks = chunks.length > 0 ? chunks : [text];
  const lastChunkIndex = usableChunks.length - 1;
  return usableChunks.map((chunk, index) => ({
    key: chunkKey(first.key, index, usableChunks.length),
    domId: transcriptParagraphLineDomId(chunkKey(first.key, index, usableChunks.length)),
    sourceIndex: first.sourceIndex,
    text: chunk,
    lines: group,
    isFirstChunkOfGroup: index === 0,
    isFinalChunkOfGroup: index === lastChunkIndex,
  }));
}

/**
 * A line whose text can join its neighbour's: one owner for all of it. A line
 * still waiting for a speaker qualifies too — it only ever shares a paragraph
 * with other waiting lines (`groupAwaitingSpeaker`), so joining them prints no
 * name over anybody's words, and it keeps a waiting sentence from breaking at
 * every fragment (LUM-0294).
 */
function reflowsAsOneOwner(sentence: TranscriptParagraphLineViewModel['sentence']): boolean {
  return (
    !sentence.ownershipSpans || hasUniformKnownSpeaker(sentence) || isAwaitingSpeaker(sentence)
  );
}

/**
 * Re-flow one paragraph's immutable turn-lines into sentence-aligned display
 * rows (LUM-0233).
 *
 * Callers pass one paragraph's own `lines` only — every merge candidate this
 * function considers therefore already shares one canonical owner, because
 * `projectTranscriptParagraphsWithWork` never puts two owners' turns in the
 * same paragraph. The one paragraph that holds unattributed turns together is
 * a live lane's group of lines still waiting for a speaker, and joining those
 * names nobody. This function adds no owner check of its own; it relies on
 * that upstream partition and never sees across it.
 *
 * A turn merges into the next when it does not end on terminal punctuation —
 * `sentence.isComplete`, computed once at grouping time as exactly that test
 * (`transcript.ts`). A run of such turns collapses into one printed line
 * ending at the first one that does. A line that is still too long once
 * joined splits back apart, but only at a sentence end.
 */
export function reflowParagraphDisplayLines(
  lines: readonly TranscriptParagraphLineViewModel[]
): TranscriptParagraphDisplayLine[] {
  const groups: TranscriptParagraphLineViewModel[][] = [];
  for (const line of lines) {
    const openGroup = groups.at(-1);
    const openGroupTail = openGroup?.at(-1);
    if (
      openGroup &&
      openGroupTail &&
      reflowsAsOneOwner(line.sentence) &&
      reflowsAsOneOwner(openGroupTail.sentence) &&
      openGroupTail.sentence.isComplete === false
    ) {
      openGroup.push(line);
    } else {
      groups.push([line]);
    }
  }
  return groups.flatMap(reflowGroup);
}
