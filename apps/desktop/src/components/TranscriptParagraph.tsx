import { Fragment, useLayoutEffect, useRef } from 'react';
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

  return (
    <article ref={articleRef} className={rowClass} aria-labelledby={ownerId}>
      <header id={ownerId} className="lumen-transcript-turn-meta lumen-transcript-paragraph-owner">
        <TranscriptParagraphSpeakerIdentity
          sentence={first.sentence}
          speakerName={first.speakerName}
          color={first.color}
          {...(first.order ? { order: first.order } : {})}
          {...(first.voiceTag !== undefined ? { voiceTag: first.voiceTag } : {})}
          {...(first.speakerMetaTitle ? { speakerMetaTitle: first.speakerMetaTitle } : {})}
        />
      </header>
      <p className="lumen-transcript-semantic-paragraph">
        {paragraph.lines.map((line, index) => {
          const props = lineProps[index];
          return props ? (
            <Fragment key={line.key}>
              {index > 0 ? <span className="sr-only">; </span> : null}
              <TranscriptParagraphLineFragment {...props} line={line} />
            </Fragment>
          ) : null;
        })}
      </p>
    </article>
  );
}
