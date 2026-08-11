import { type Sentence, canonicalSpeakerOwnerKey } from './transcript.js';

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
 * Current data uses `turnKey`; legacy rows retain their stable sentence id.
 * Callers must supply already-grouped transcript rows with unique membership
 * keys. Raw-segment validation/coalescing belongs to the turn grouper.
 */
export function transcriptParagraphLineKey(sentence: Pick<Sentence, 'id' | 'turnKey'>): string {
  return sentence.turnKey ?? sentence.id;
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
 * Project maximal adjacent canonical-owner runs for presentation only.
 *
 * Unknown ownership is a hard boundary, including between two adjacent unknown
 * rows. Display names never participate, so identically named saved profiles
 * cannot merge. The source array and every `Sentence` object stay untouched.
 */
export function projectTranscriptParagraphsWithWork(
  sentences: readonly Sentence[],
  identities?: ReadonlyMap<string, string>
): MeasuredTranscriptParagraphProjection {
  type ParagraphDraft = Omit<TranscriptParagraphViewModel, 'lines'> & {
    lines: TranscriptParagraphLineViewModel[];
  };
  const paragraphs: ParagraphDraft[] = [];
  let visitedLines = 0;
  let appendedLines = 0;

  for (const [sourceIndex, sentence] of sentences.entries()) {
    visitedLines += 1;
    const owner = canonicalSpeakerOwnerKey(sentence.speakerId, identities);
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
  identities?: ReadonlyMap<string, string>
): TranscriptParagraphViewModel[] {
  return projectTranscriptParagraphsWithWork(sentences, identities).paragraphs;
}
