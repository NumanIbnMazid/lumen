import { Fragment, useLayoutEffect, useRef } from 'react';
import { reflowParagraphDisplayLines } from '../lib/transcriptParagraphReflow.js';
import type { TranscriptParagraphDisplayLine } from '../lib/transcriptParagraphReflow.js';
import {
  AWAITING_SPEAKER_OWNER_KEY,
  type TranscriptParagraphLineViewModel,
  type TranscriptParagraphViewModel,
  isBriefUnnamedReply,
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
  const isEstimatedTime = lineProps.some((props) => props.isEstimatedTime);
  // The block ends where its LAST line ends. A single-line block ends at its
  // own line, which is what `first` already carries.
  //
  // This span and `paragraph.lines.length` are handed down to the header
  // because only this component knows them. The picker can reach a segment
  // count, but the grouper folds segments into rows, so that number would
  // contradict the transcript the reader is looking at.
  const blockEndMs = (lineProps.at(-1) ?? first).sentence.endMs;

  // The reader-visible half of the header-reprint fix (LUM-0192 paragraph
  // lane): a paragraph whose first line resumes the same speaker across a
  // bounded, honestly-unattributed gap does not reprint the name and avatar
  // it already printed on the block above the interruption.
  //
  // `continuationTime` is always computed (used inside the sr-only phrase
  // below regardless of paragraph length) even though it is not always
  // *shown*: `timeSpan` alone cannot carry a visible header here for a
  // single-line paragraph — it is a *range* across several lines and is
  // `null` by design for exactly the single-line shape this rule fires on
  // (`paragraphTimeSpanLabel`) — but the single point it would otherwise
  // fall back to is the exact timestamp the first line's own per-line meta
  // already prints one row down, so showing it a second time in the header
  // would be a visible duplicate for no reason (independent review, round 2:
  // "a single-line continuation must not visibly print the same timestamp
  // twice"). The header's own accessible name never depended on this visible
  // fallback in the first place — see the `sr-only` span below — so nothing
  // is lost by not showing it.
  const isContinuation = paragraph.isContinuation;
  // Lines still waiting for a speaker share a heading only for reading
  // (LUM-0294). Nothing says one person spoke them, so the heading of such a
  // group offers no "change speaker for all N lines"; each line keeps its own.
  const waitingGroup =
    paragraph.canonicalOwnerKey === AWAITING_SPEAKER_OWNER_KEY && paragraph.lines.length > 1;
  // An unnamed reply of one or two words takes one quiet row (LUM-0307): its
  // heading stays for screen readers only, and its line keeps its own
  // change-speaker action. The streaming tail is left alone so it never
  // changes shape while the words arrive.
  const briefReply = isBriefUnnamedReply(paragraph) && first.liveTextRef === undefined;
  const continuationTime = isContinuation
    ? `${isEstimatedTime ? 'estimated position ' : ''}${timeSpan ?? first.formatTime(first.displayMs)}`
    : null;

  return (
    /*
      Still named by its header (LUM-0194). For an ordinary block that name is
      computed by walking the header's subtree, where a descendant's own
      `aria-label` wins — so the speaker-name button in there carries what it
      does as a description instead, or every block would announce "…
      Change speaker for all 3 lines here" as part of its name (see
      `actionAsDescription`). A continuation block's header names itself the
      same way — from content — rather than an `aria-label` on the `<header>`
      itself: a `<header>` nested inside `<article>` has no `banner` role, so
      HTML-AAM maps it to `generic`, and ARIA prohibits `aria-label`/
      `aria-labelledby` on `generic` — a conforming user agent may ignore it,
      degrading the block's computed name to the bare time (independent
      review, round 2). So the reader sees only a time; the screen reader
      hears the speaker's name and "continued" from an `sr-only` span's
      CONTENT instead, the same mechanism the ordinary branch already relies
      on, not an attribute a spec-following UA is allowed to drop.
    */
    <article
      ref={articleRef}
      className={briefReply ? `${rowClass} lumen-transcript-paragraph-row--brief-reply` : rowClass}
      aria-labelledby={ownerId}
    >
      <header
        id={ownerId}
        className={
          briefReply ? 'sr-only' : 'lumen-transcript-turn-meta lumen-transcript-paragraph-owner'
        }
      >
        {briefReply ? (
          first.speakerName
        ) : isContinuation ? (
          <>
            <span className="sr-only">{`${first.speakerName}, continued at ${continuationTime}`}</span>
            {timeSpan ? (
              // A genuine multi-line range is still worth showing visually —
              // new information, not a repeat of any one line's own time —
              // but the `sr-only` span above is now the block's sole name
              // source, so this stays `aria-hidden` rather than feeding the
              // computed name the same range a second time.
              <span
                className="lumen-transcript-paragraph-time-span lumen-transcript-time"
                aria-hidden="true"
              >
                {isEstimatedTime ? `≈ ${timeSpan}` : timeSpan}
              </span>
            ) : null}
          </>
        ) : (
          <>
            <TranscriptParagraphSpeakerIdentity
              sentence={first.sentence}
              speakerName={first.speakerName}
              color={first.color}
              {...(first.order ? { order: first.order } : {})}
              {...(first.voiceTag !== undefined ? { voiceTag: first.voiceTag } : {})}
              {...(first.speakerMetaTitle ? { speakerMetaTitle: first.speakerMetaTitle } : {})}
              blockEndMs={blockEndMs}
              blockLineCount={paragraph.lines.length}
              {...(first.speakerCorrection && !waitingGroup
                ? { speakerCorrection: first.speakerCorrection }
                : {})}
            />
            {timeSpan ? (
              <span className="lumen-transcript-paragraph-time-span lumen-transcript-time">
                {isEstimatedTime ? `≈ ${timeSpan}` : timeSpan}
              </span>
            ) : null}
          </>
        )}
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
