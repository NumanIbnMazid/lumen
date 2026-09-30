import { type Sentence, canonicalSpeakerOwnerKey } from './transcript.js';
import { hasUniformKnownSpeaker, isAwaitingSpeaker } from './transcriptReading.js';

export interface TranscriptParagraphLineViewModel {
  /** React/data identity for this immutable backend turn. */
  readonly key: string;
  /** Selector-independent DOM id; stable across canonical-owner regrouping. */
  readonly domId: string;
  /** Stable position in the projected transcript, used in correction names. */
  readonly sourceIndex: number;
  /** The original display sentence. Projection never concatenates or mutates it. */
  readonly sentence: Sentence;
}

export interface TranscriptParagraphViewModel {
  /** The first immutable line anchors paragraph identity through adjacent merges. */
  readonly key: string;
  readonly canonicalOwnerKey: string | null;
  /**
   * True when this paragraph's first line resumes the last-named speaker
   * across a bounded, honestly-unattributed gap — `Sentence.continuesSpeaker`
   * as `stepSpeakerContinuation`/`markSpeakerContinuations` already computed
   * it, read straight off the first line's own sentence and never
   * re-derived here. A caller that never ran the continuation pass over its
   * rows leaves every sentence's `continuesSpeaker` unset, so every paragraph
   * simply opens a fresh header, exactly as before this field existed.
   *
   * Structurally can only ever be true for a paragraph whose owner is
   * non-null: an unattributed row can never open a paragraph that continues
   * anybody (`stepSpeakerContinuation` never marks one), and the `owner !==
   * null` guard below is a second, local line of defence for that same
   * invariant — an unattributed row must never be read as a continuation of
   * either neighbour (LUM-0230).
   */
  readonly isContinuation: boolean;
  readonly lines: readonly TranscriptParagraphLineViewModel[];
}

export interface TranscriptParagraphProjectionWork {
  readonly visitedLines: number;
  readonly appendedLines: number;
  readonly copiedLineReferences: number;
}

export interface MeasuredTranscriptParagraphProjection {
  readonly paragraphs: TranscriptParagraphViewModel[];
  readonly work: TranscriptParagraphProjectionWork;
}

/**
 * Source-specific fragments use their distinct view key. Ordinary current
 * turns and legacy rows retain their existing identity. Raw-segment grouping
 * belongs to the turn grouper.
 */
export function transcriptParagraphLineKey(
  sentence: Pick<Sentence, 'id' | 'turnKey' | 'displayKey'>
): string {
  return sentence.displayKey ?? sentence.turnKey ?? sentence.id;
}

/**
 * Encode arbitrary legacy ids without hashing them. Delimiters keep code points
 * unambiguous while current `turn-*` keys remain human-readable in devtools.
 */
export function transcriptParagraphLineDomId(lineKey: string): string {
  const encoded = Array.from(lineKey, (character) => {
    return /[A-Za-z0-9-]/.test(character)
      ? character
      : `_u${character.codePointAt(0)?.toString(16) ?? '0'}_`;
  }).join('');
  return `transcript-line-${encoded}`;
}

function lineViewModel(sentence: Sentence, sourceIndex: number): TranscriptParagraphLineViewModel {
  const key = transcriptParagraphLineKey(sentence);
  return { key, domId: transcriptParagraphLineDomId(key), sourceIndex, sentence };
}

/**
 * Owner key shared by consecutive lines still waiting for a speaker when a live
 * lane asks for them to be grouped. It can never equal a speaker's key: those
 * are `speaker:<id>` or an identity id, and neither contains a NUL.
 */
export const AWAITING_SPEAKER_OWNER_KEY = '\u0000awaiting-speaker';

export interface TranscriptParagraphProjectionOptions {
  /**
   * Live captions only: consecutive lines nobody has decided yet
   * (`isAwaitingSpeaker`) share one paragraph and one "Unknown speaker"
   * heading instead of printing the same heading and time over every fragment
   * (LUM-0294). They never join a named line, a line the engine withdrew or a
   * line a reader marked as nobody, and no name is printed over them.
   */
  readonly groupAwaitingSpeaker?: boolean;
}

/**
 * Project maximal adjacent canonical-owner runs for presentation only.
 *
 * Unknown ownership is a hard boundary, including between two adjacent unknown
 * rows — with one exception a live lane opts into: lines still waiting for a
 * speaker ({@link TranscriptParagraphProjectionOptions.groupAwaitingSpeaker}).
 * Display names never participate, so identically named saved profiles cannot
 * merge. The source array and every `Sentence` object stay untouched.
 */
export function projectTranscriptParagraphsWithWork(
  sentences: readonly Sentence[],
  identities?: ReadonlyMap<string, string>,
  options?: TranscriptParagraphProjectionOptions
): MeasuredTranscriptParagraphProjection {
  type ParagraphDraft = Omit<TranscriptParagraphViewModel, 'lines'> & {
    lines: TranscriptParagraphLineViewModel[];
  };
  const paragraphs: ParagraphDraft[] = [];
  let visitedLines = 0;
  let appendedLines = 0;

  for (const [sourceIndex, sentence] of sentences.entries()) {
    visitedLines += 1;
    const awaiting = options?.groupAwaitingSpeaker === true && isAwaitingSpeaker(sentence);
    // Shared profile names cannot collapse distinct acoustic IDs in current data.
    const owner = awaiting
      ? AWAITING_SPEAKER_OWNER_KEY
      : sentence.ownershipSpans
        ? hasUniformKnownSpeaker(sentence)
          ? canonicalSpeakerOwnerKey(sentence.speakerId)
          : null
        : canonicalSpeakerOwnerKey(sentence.speakerId, identities);
    const line = lineViewModel(sentence, sourceIndex);
    const previous = paragraphs.at(-1);

    if (owner !== null && previous?.canonicalOwnerKey === owner) {
      previous.lines.push(line);
      appendedLines += 1;
      continue;
    }

    paragraphs.push({
      key: `transcript-paragraph-${line.key}`,
      canonicalOwnerKey: owner,
      // A speaker who resumes after a brief unnamed reply prints their name again:
      // the reply sits in one quiet row (LUM-0307), and without the name the reply
      // would read as a line of their own block.
      isContinuation:
        !awaiting &&
        owner !== null &&
        sentence.continuesSpeaker === true &&
        !(previous !== undefined && isBriefUnnamedReply(previous)),
      lines: [line],
    });
    appendedLines += 1;
  }

  return {
    paragraphs,
    work: { visitedLines, appendedLines, copiedLineReferences: 0 },
  };
}

export function projectTranscriptParagraphs(
  sentences: readonly Sentence[],
  identities?: ReadonlyMap<string, string>,
  options?: TranscriptParagraphProjectionOptions
): TranscriptParagraphViewModel[] {
  return projectTranscriptParagraphsWithWork(sentences, identities, options).paragraphs;
}

/** At most this many words, and this many characters, make a reply "brief". */
const BRIEF_REPLY_MAX_WORDS = 2;
const BRIEF_REPLY_MAX_CHARS = 24;

let wordSegmenter: Intl.Segmenter | null | undefined;

/**
 * Words as a reader counts them. Splitting on spaces would count a sentence in
 * a script written without them (Japanese, Chinese, Thai) as one word, so the
 * platform's word segmentation is used where it exists.
 */
function wordCount(text: string): number {
  if (wordSegmenter === undefined) {
    wordSegmenter =
      typeof Intl !== 'undefined' && typeof Intl.Segmenter === 'function'
        ? new Intl.Segmenter(undefined, { granularity: 'word' })
        : null;
  }
  if (!wordSegmenter) return text.split(/\s+/).filter(Boolean).length;
  let words = 0;
  for (const segment of wordSegmenter.segment(text)) {
    if (segment.isWordLike) words += 1;
  }
  return words;
}

/**
 * A reply of one or two words that nobody was found for ("Yes.", "Thank you.")
 * sits in one quiet row instead of under its own "Unknown speaker" heading
 * (LUM-0307, the owner's decision until LUM-0305 names such replies). Only a
 * paragraph of that one line with no owner at all qualifies: a line with any
 * named slice, a group of lines still waiting for a speaker, and a longer line
 * keep their heading.
 */
export function isBriefUnnamedReply(paragraph: TranscriptParagraphViewModel): boolean {
  const only = paragraph.lines.length === 1 ? paragraph.lines[0]?.sentence : undefined;
  if (!only || paragraph.canonicalOwnerKey !== null || only.speakerId !== null) return false;
  if (only.ownershipSpans?.some((span) => span.speakerId !== null)) return false;
  const text = only.text.trim();
  if (text.length === 0 || text.length > BRIEF_REPLY_MAX_CHARS) return false;
  const words = wordCount(text);
  return words > 0 && words <= BRIEF_REPLY_MAX_WORDS;
}
