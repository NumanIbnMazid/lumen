import { Fragment, useLayoutEffect, useRef } from 'react';
import { reflowParagraphDisplayLines } from '../lib/transcriptParagraphReflow.js';
import type { TranscriptParagraphDisplayLine } from '../lib/transcriptParagraphReflow.js';
import type {
  TranscriptParagraphLineViewModel,
  TranscriptParagraphViewModel,
} from '../lib/transcriptParagraphs.js';
import {
  TranscriptParagraphLineFragment,
  TranscriptParagraphSpeakerIdentity,
  type TranscriptSentenceRowProps,
} from './TranscriptSentenceRow.js';

export interface TranscriptParagraphProps {
  paragraph: TranscriptParagraphViewModel;
  getLineProps: (
    line: TranscriptParagraphLineViewModel,
    paragraphLineIndex: number
  ) => TranscriptSentenceRowProps;
}

interface CapturedCorrectionFocus {
  readonly lineKey: string;
  readonly target: HTMLElement;
}

function capturedCorrectionFocus(): CapturedCorrectionFocus | null {
  if (typeof document === 'undefined' || !(document.activeElement instanceof HTMLElement)) {
    return null;
  }
  const lineKey = document.activeElement.dataset.transcriptLineCorrection;
  return lineKey ? { lineKey, target: document.activeElement } : null;
}

/**
 * Header-level time range for a multi-line paragraph, so a reader scrolled to
 * the middle of a long same-speaker stretch can still place it in the
 * recording (LUM-0207 design review, cause 3: the header renders once, and a
 * reader mid-paragraph otherwise sees only that one line's own timestamp).
 * Built only from the `displayMs`/`formatTime` each line already carries —
 * no new field. A single-line paragraph already shows that one timestamp on
 * the line itself, so a repeated range there would just be noise, and two
 * lines close enough to format identically collapse to one time rather than
 * an empty-looking "00:08–00:08".
 */
function paragraphTimeSpanLabel(
  first: TranscriptSentenceRowProps,
  last: TranscriptSentenceRowProps | undefined
): string | null {
  if (!last) return null;
  const start = first.formatTime(first.displayMs);
  const end = last.formatTime(last.displayMs);
  return start === end ? null : `${start}–${end}`;
}

/**
 * Structural transcript paragraph: one canonical-owner article and one real
 * paragraph, with immutable/correctable child turns retained as keyed spans.
 */
export function TranscriptParagraph({ paragraph, getLineProps }: TranscriptParagraphProps) {
  const articleRef = useRef<HTMLElement>(null);
  // React reads the old tree before committing a regroup. Remembering its
  // focused immutable line lets the surviving/new paragraph restore the same
  // correction target after that line moves under a different article.
  const capturedFocus = capturedCorrectionFocus();
  const lineProps = paragraph.lines.map((line, index) => getLineProps(line, index));
  const first = lineProps[0];
  const last = paragraph.lines.length > 1 ? lineProps.at(-1) : undefined;

  // The still-streaming tail owns a DOM-patched text node (`liveTextRef`);
  // re-flowing text into it would leave that patch target holding stitched
  // text the patcher never wrote (`transcriptRowUi.ts:patchTailTextContent`
  // only ever replaces this turn's own raw text). It is always the
  // paragraph's own last line when present (`appendTailParagraph`) — the
  // trailing check is defensive, not load-bearing, so an unexpected shape
  // simply skips the special case rather than silently dropping content.
  const liveLineIndex = paragraph.lines.findIndex(
    (_, index) => lineProps[index]?.liveTextRef !== undefined
  );
  const liveLineIsTrailing = liveLineIndex !== -1 && liveLineIndex === paragraph.lines.length - 1;
  const reflowSource = liveLineIsTrailing
    ? paragraph.lines.slice(0, liveLineIndex)
    : paragraph.lines;
  const displayLines: TranscriptParagraphDisplayLine[] = reflowParagraphDisplayLines(reflowSource);
  if (liveLineIsTrailing) {
    const liveLine = paragraph.lines[liveLineIndex];
    if (liveLine) {
      displayLines.push({
        key: liveLine.key,
        domId: liveLine.domId,
        sourceIndex: liveLine.sourceIndex,
        text: liveLine.sentence.text,
        lines: [liveLine],
        isFirstChunkOfGroup: true,
        isFinalChunkOfGroup: true,
      });
    }
  }
  const linePropsByLine = new Map(
    paragraph.lines.map((line, index) => [line, lineProps[index]] as const)
  );

  useLayoutEffect(() => {
    if (!capturedFocus || capturedFocus.target.isConnected) return;
    const active = document.activeElement;
    if (
      active &&
      active !== document.body &&
      active !== document.documentElement &&
      active.isConnected
    ) {
      return;
    }
    const target = Array.from(
      articleRef.current?.querySelectorAll<HTMLButtonElement>(
        '[data-transcript-line-correction]'
      ) ?? []
    ).find((candidate) => candidate.dataset.transcriptLineCorrection === capturedFocus.lineKey);
    if (target && document.activeElement !== target) target.focus({ preventScroll: true });
  });

  if (!first) return null;

  const isLatest = lineProps.some((props) => props.isLatest);
  const isSpeakingNow = lineProps.some((props) => props.isSpeakingNow);
  const isNewRow = lineProps.some((props) => props.isNewRow);
  const rowClass = [
    'lumen-transcript-row lumen-transcript-turn lumen-transcript-paragraph-row',
    isLatest ? 'transcript-tail' : 'lumen-transcript-row-virtual',
    isSpeakingNow ? 'lumen-transcript-turn--live' : '',
    isNewRow && !isLatest ? 'transcript-row-enter' : '',
    first.className ?? '',
  ]
    .filter(Boolean)
    .join(' ');
  const ownerId = `${paragraph.lines[0]?.domId ?? paragraph.key}-owner`;
  const timeSpan = paragraphTimeSpanLabel(first, last);
  // The block ends where its LAST line ends. A single-line block ends at its
  // own line, which is what `first` already carries.
  //
  // This span and `paragraph.lines.length` are handed down to the header
  // because only this component knows them. The picker can reach a segment
  // count, but the grouper folds segments into rows, so that number would
  // contradict the transcript the reader is looking at.
  const blockEndMs = (lineProps.at(-1) ?? first).sentence.endMs;

  return (
    /*
      Still named by its header (LUM-0194). That name is computed by walking the
      header's subtree, where a descendant's own `aria-label` wins — so the
      speaker-name button in there carries what it does as a description
      instead, or every block would announce "… Change speaker for all 3 lines
      here" as part of its name. See `actionAsDescription`.
    */
    <article ref={articleRef} className={rowClass} aria-labelledby={ownerId}>
      <header id={ownerId} className="lumen-transcript-turn-meta lumen-transcript-paragraph-owner">
        <TranscriptParagraphSpeakerIdentity
          sentence={first.sentence}
          speakerName={first.speakerName}
          color={first.color}
          {...(first.order ? { order: first.order } : {})}
          {...(first.voiceTag !== undefined ? { voiceTag: first.voiceTag } : {})}
          {...(first.speakerMetaTitle ? { speakerMetaTitle: first.speakerMetaTitle } : {})}
          blockEndMs={blockEndMs}
          blockLineCount={paragraph.lines.length}
          {...(first.speakerCorrection ? { speakerCorrection: first.speakerCorrection } : {})}
        />
        {timeSpan ? (
          <span className="lumen-transcript-paragraph-time-span lumen-transcript-time">
            {timeSpan}
          </span>
        ) : null}
      </header>
      <p className="lumen-transcript-semantic-paragraph">
        {displayLines.map((displayLine, index) => {
          const primaryLine = displayLine.lines[0];
          const props = primaryLine ? linePropsByLine.get(primaryLine) : undefined;
          return props ? (
            <Fragment key={displayLine.key}>
              {index > 0 ? <span className="sr-only lumen-sr-separator">; </span> : null}
              <TranscriptParagraphLineFragment {...props} displayLine={displayLine} />
            </Fragment>
          ) : null;
        })}
      </p>
    </article>
  );
}
