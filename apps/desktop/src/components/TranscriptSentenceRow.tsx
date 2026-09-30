import { type Ref, memo, useLayoutEffect, useRef, useState } from 'react';
import { isUnknownSpeakerLabel } from '../lib/speakerDisplay.js';
import { type Sentence, type SpeakerChrome, isAutoHealedSentence } from '../lib/transcript.js';
import type { TranscriptParagraphDisplayLine } from '../lib/transcriptParagraphReflow.js';
import { hasUniformSpeaker, isAwaitingSpeaker } from '../lib/transcriptReading.js';
import { patchTailTextContent, transcriptSentenceTextClass } from '../lib/transcriptRowUi.js';
import type { TailViewState } from '../lib/transcriptTailView.js';
import { SpeakerAvatar } from './SpeakerAvatar.js';
import { SpeakerVoiceTag } from './SpeakerVoiceTag.js';
import {
  TranscriptOwnedText,
  TranscriptOwnershipControls,
  mixedOwnership,
} from './TranscriptOwnership.js';
import {
  TranscriptSpeakerCorrectionBadge,
  type TranscriptSpeakerCorrectionUi,
} from './TranscriptSpeakerAssignMenu.js';

export interface TranscriptSentenceRowProps {
  sentence: Sentence;
  speakerName: string;
  speakerNameForId?: ((id: string | null) => string) | undefined;
  color: SpeakerChrome;
  /** Stable speaker ordering — drives the avatar's palette slot. */
  order?: string[];
  /**
   * Non-colour differentiator for a still-unnamed live speaker (LUM-0134).
   * Keyed on the diarization id, so two concurrent `Unknown speaker` rows get
   * different letters. Ignored once the row has a distinguishing name.
   */
  voiceTag?: string | null;
  displayMs: number;
  /** Legacy playback positions are estimates, not exact transcript timestamps. */
  isEstimatedTime?: boolean;
  formatTime: (ms: number) => string;
  isLatest: boolean;
  /** The active line: the live tail, or the line under the playback head. */
  isSpeakingNow: boolean;
  /**
   * Words are still arriving on this line. Only this draws the `Live` badge
   * and the typing cursor: a saved line under the playback head, or a finished
   * line that happens to lack final punctuation, is not live. The streaming
   * tail (rendered with `liveTextRef`) always is.
   */
  isLiveTail?: boolean;
  isPlaybackHighlight?: boolean;
  showJumpFlash?: boolean;
  speakerMetaTitle?: string;
  size?: 'sm' | 'md';
  className?: string;
  activeLineRef?: Ref<HTMLDivElement> | undefined;
  onSeek?: (() => void) | undefined;
  liveTextRef?: Ref<HTMLSpanElement> | undefined;
  speakerCorrection?: TranscriptSpeakerCorrectionUi;
  isNewRow?: boolean;
  /** Invalidates memo when stable speaker callbacks refresh assigned names. */
  speakerLabelRevision?: string;
  /** Review-mode clip export (LUM-0120). Stable identity — memo-compared. */
  onExportClip?: ((sentence: Sentence) => void) | undefined;
  /** Review-mode text correction (LUM-0251/owner report). Stable identity — memo-compared. */
  onEditText?: ((sentence: Sentence, nextText: string) => void | Promise<void>) | undefined;
}

function TranscriptSentenceRowInner({
  sentence,
  speakerName,
  speakerNameForId,
  color,
  order,
  voiceTag,
  displayMs,
  isEstimatedTime = false,
  formatTime,
  isLatest,
  isSpeakingNow,
  isLiveTail = false,
  isPlaybackHighlight = false,
  showJumpFlash = false,
  speakerMetaTitle,
  size = 'md',
  className = '',
  activeLineRef,
  onSeek,
  liveTextRef,
  speakerCorrection,
  isNewRow = false,
  speakerLabelRevision: _speakerLabelRevision,
  onExportClip,
}: TranscriptSentenceRowProps) {
  const live = isLiveTail || liveTextRef != null;
  const textClass = transcriptSentenceTextClass({
    isComplete: sentence.isComplete,
    isSpeakingNow,
    isPlaybackHighlight,
    isJumpFlash: showJumpFlash,
  });
  const bodyClass = size === 'sm' ? 'text-[13px] leading-[1.55]' : 'text-[15px] leading-[1.55]';
  const accentColor =
    typeof color.labelStyle.color === 'string'
      ? color.labelStyle.color
      : 'var(--lumen-text-secondary)';
  const wasAutoHealed = isAutoHealedSentence(sentence);
  // The name is the same literal string for every unpromoted speaker, so it
  // cannot separate two of them. Only then does the voice tag take the marker
  // slot — a named row already distinguishes itself and stays untouched.
  const markerVoiceTag = voiceTag && isUnknownSpeakerLabel(speakerName) ? voiceTag : null;

  const speakerControl =
    speakerCorrection && !mixedOwnership(sentence) ? (
      <TranscriptSpeakerCorrectionBadge
        currentLabel={speakerName}
        labelStyle={color.labelStyle}
        isOpen={speakerCorrection.openSentenceId === sentence.id}
        onOpen={(rect) => speakerCorrection.onOpen(sentence, rect)}
      />
    ) : (
      <span
        className="lumen-transcript-speaker-name pointer-events-none"
        style={{ color: accentColor }}
        title={speakerMetaTitle}
      >
        {speakerName}
      </span>
    );

  const ownershipControls = (
    <TranscriptOwnershipControls
      sentence={sentence}
      speakerName={speakerNameForId}
      correction={speakerCorrection}
      formatTime={formatTime}
      compactUniform
    />
  );
  const textContent = liveTextRef ? (
    <>
      {ownershipControls}
      <span ref={liveTextRef} />
      {!sentence.isComplete && (
        <span className="transcript-cursor ml-0.5 inline-block align-middle" aria-hidden="true" />
      )}
    </>
  ) : (
    <>
      {ownershipControls}
      <TranscriptOwnedText sentence={sentence} speakerName={speakerNameForId} />
      {live && !sentence.isComplete && (
        <span className="transcript-cursor ml-0.5 inline-block align-middle" aria-hidden="true" />
      )}
    </>
  );

  const timeEl = onSeek ? (
    <button
      type="button"
      onClick={() => onSeek()}
      className="lumen-transcript-time lumen-transcript-time--clickable"
      title={isEstimatedTime ? 'Jump to estimated position' : 'Jump to this moment'}
      aria-label={
        isEstimatedTime ? `Jump to estimated position ${formatTime(displayMs)}` : undefined
      }
    >
      {isEstimatedTime ? '≈ ' : ''}
      {formatTime(displayMs)}
    </button>
  ) : (
    <span
      className="lumen-transcript-time"
      title={isEstimatedTime ? 'Estimated position' : undefined}
    >
      {isEstimatedTime ? '≈ ' : ''}
      {formatTime(displayMs)}
    </span>
  );

  const clipControl =
    onExportClip && sentence.isComplete ? (
      <button
        type="button"
        className="lumen-interactive-hover rounded px-1"
        style={{ color: 'var(--lumen-text-muted)', lineHeight: 1 }}
        title="Export an audio clip of this moment (±2s)"
        aria-label="Export an audio clip of this moment"
        onClick={() => onExportClip(sentence)}
      >
        <svg
          width="11"
          height="11"
          viewBox="0 0 16 16"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.6"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
        >
          <path d="M8 2v8m0 0 3-3m-3 3L5 7M3 13h10" />
        </svg>
      </button>
    ) : null;

  const correctedStatus = (
    <span
      className="lumen-transcript-corrected-slot"
      data-visible={wasAutoHealed}
      {...(wasAutoHealed
        ? {
            title:
              'Speaker was auto-corrected — the engine matched this voice to the right speaker',
            'aria-label': 'Speaker auto-corrected',
          }
        : { 'aria-hidden': true })}
    >
      <span className="lumen-transcript-corrected">
        <svg viewBox="0 0 16 16" fill="none" className="h-3 w-3" aria-hidden>
          <title>Auto-corrected</title>
          <path
            d="M13.5 4.5 6.5 11.5 3 8"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      </span>
    </span>
  );

  const continuationCorrection = speakerCorrection ? (
    <button
      type="button"
      aria-haspopup="menu"
      aria-expanded={speakerCorrection.openSentenceId === sentence.id}
      aria-label={`${speakerName}. Change speaker for this line`}
      title="Change speaker for this line"
      onClick={(event) => {
        event.stopPropagation();
        speakerCorrection.onOpen(sentence, event.currentTarget.getBoundingClientRect());
      }}
      className="lumen-transcript-continuation-speaker-action lumen-interactive-hover"
      style={{ color: accentColor }}
    >
      <svg
        width="12"
        height="12"
        viewBox="0 0 16 16"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.5"
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden
      >
        <title>Change speaker for this line</title>
        <circle cx="6" cy="5" r="2.25" />
        <path d="M2.5 12c.5-2 1.75-3 3.5-3 1.1 0 2 .35 2.7 1" />
        <path d="m10 11 3-3m0 0v2.5M13 8h-2.5" />
      </svg>
    </button>
  ) : null;

  const rowClass = [
    'lumen-transcript-row lumen-transcript-turn',
    sentence.continuesSpeaker ? 'lumen-transcript-turn--continuation' : '',
    isLatest ? 'transcript-tail' : 'lumen-transcript-row-virtual',
    isSpeakingNow ? 'lumen-transcript-turn--live' : '',
    isNewRow && !isLatest ? 'transcript-row-enter' : '',
    className,
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <article ref={activeLineRef} className={rowClass}>
      <header className="lumen-transcript-turn-meta">
        {timeEl}
        {sentence.continuesSpeaker ? (
          <>
            <span className="sr-only lumen-sr-separator">, </span>
            {clipControl}
            {continuationCorrection}
            {correctedStatus}
            {live ? (
              <span className="lumen-pill lumen-pill-live ml-auto text-[9px]">Live</span>
            ) : null}
          </>
        ) : (
          <>
            {/*
          These pieces sit side by side through CSS, with nothing between them
          in the markup — so the accessible name concatenated into
          "00:08?Unknown speakerAuto-corrected:" and a screen reader read two
          fields as one word (LUM-0194). The separators are invisible; they
          exist only so the timestamp, the speaker and any marker are heard as
          the distinct things they look like.
        */}
            <span className="sr-only lumen-sr-separator">, </span>
            {clipControl}
            {/* Speaker identity appears once at the start of a visual paragraph. */}
            {markerVoiceTag ? (
              <SpeakerVoiceTag tag={markerVoiceTag} color={accentColor} />
            ) : sentence.speakerId && order ? (
              <SpeakerAvatar
                name={speakerName}
                speakerId={sentence.speakerId}
                order={order}
                size={18}
              />
            ) : (
              <span
                className="lumen-transcript-turn-dot"
                style={{ background: accentColor }}
                aria-hidden
              />
            )}
            {speakerControl}
            <span className="sr-only lumen-sr-separator">, </span>
            {correctedStatus}
            <span className="lumen-transcript-turn-colon" style={{ color: accentColor }}>
              :
            </span>
            {live ? (
              <span className="lumen-pill lumen-pill-live ml-auto text-[9px]">Live</span>
            ) : null}
          </>
        )}
      </header>
      <p className={`lumen-transcript-turn-text ${bodyClass} ${textClass}`}>{textContent}</p>
    </article>
  );
}

export interface TranscriptParagraphSpeakerIdentityProps {
  sentence: Sentence;
  speakerName: string;
  color: SpeakerChrome;
  order?: string[];
  voiceTag?: string | null;
  speakerMetaTitle?: string;
  /** End of the block's span — the last line's end, not the first's. */
  blockEndMs?: number;
  /** Rows under this header, as the reader sees them. */
  blockLineCount?: number;
  speakerCorrection?: TranscriptSpeakerCorrectionUi;
}

/**
 * Speaker chrome rendered once for a canonical-owner paragraph.
 *
 * The name here is the block's root: it stands for every line beneath it, and
 * a reader who wants the whole block reassigned reaches for it first. It used
 * to be an inert `<span>` with `pointer-events-none` while each line below
 * carried its own picker, so that reader clicked the name, got nothing, and
 * had to correct the block one row at a time (owner report, finding 5).
 *
 * It becomes a button only when the surface passes `onOpenBlock`. Without it
 * the header stays exactly as it shipped rather than offering a dead control.
 */
export function TranscriptParagraphSpeakerIdentity({
  sentence,
  speakerName,
  color,
  order,
  voiceTag,
  speakerMetaTitle,
  blockEndMs,
  blockLineCount,
  speakerCorrection,
}: TranscriptParagraphSpeakerIdentityProps) {
  const accentColor =
    typeof color.labelStyle.color === 'string'
      ? color.labelStyle.color
      : 'var(--lumen-text-secondary)';
  const markerVoiceTag = voiceTag && isUnknownSpeakerLabel(speakerName) ? voiceTag : null;
  const openBlock = !mixedOwnership(sentence) ? speakerCorrection?.onOpenBlock : undefined;
  const lineCount = Math.max(1, blockLineCount ?? 1);

  return (
    <>
      {markerVoiceTag ? (
        <SpeakerVoiceTag tag={markerVoiceTag} color={accentColor} />
      ) : sentence.speakerId && order ? (
        <SpeakerAvatar name={speakerName} speakerId={sentence.speakerId} order={order} size={18} />
      ) : (
        <span
          className="lumen-transcript-turn-dot"
          style={{ background: accentColor }}
          aria-hidden
        />
      )}
      {openBlock ? (
        <TranscriptSpeakerCorrectionBadge
          currentLabel={speakerName}
          labelStyle={color.labelStyle}
          isOpen={
            speakerCorrection?.openBlockSentenceId === sentence.id &&
            speakerCorrection?.openBlockEndMs === (blockEndMs ?? sentence.endMs)
          }
          actionLabel={
            lineCount > 1
              ? `Change speaker for all ${lineCount} lines here`
              : 'Change speaker for this line'
          }
          {...(speakerMetaTitle ? { metaTitle: speakerMetaTitle } : {})}
          actionAsDescription
          onOpen={(anchorRect) =>
            openBlock({ sentence, endMs: blockEndMs ?? sentence.endMs, lineCount }, anchorRect)
          }
        />
      ) : (
        <span
          className="lumen-transcript-speaker-name pointer-events-none"
          style={{ color: accentColor }}
          title={speakerMetaTitle}
        >
          {speakerName}
        </span>
      )}
      <span className="lumen-transcript-turn-colon" style={{ color: accentColor }}>
        :
      </span>
    </>
  );
}

export interface TranscriptParagraphLineFragmentProps extends TranscriptSentenceRowProps {
  /**
   * The row to print — one or more immutable turns re-flowed to a
   * sentence-aligned boundary (LUM-0233). `sentence` above is always the
   * first covered turn's own sentence; `displayLine.lines` is the full
   * covered set a correction on this row must reach.
   */
  displayLine: TranscriptParagraphDisplayLine;
}

/**
 * One re-flowed display row inside a semantic speaker paragraph: either a
 * single immutable turn (unchanged from before LUM-0233), several turns whose
 * shared mid-sentence boundary was merged into one printed line, or one slice
 * of a single turn's text that ran too long and was split at a sentence end.
 * The surrounding paragraph may regroup; this fragment's key, id and control
 * id do not depend on that grouping.
 */
export function TranscriptParagraphLineFragment({
  displayLine,
  sentence,
  speakerName,
  speakerNameForId,
  color,
  displayMs,
  isEstimatedTime = false,
  formatTime,
  isSpeakingNow,
  isLiveTail = false,
  isPlaybackHighlight = false,
  showJumpFlash = false,
  size = 'md',
  onSeek,
  liveTextRef,
  speakerCorrection,
  isNewRow = false,
  onExportClip,
  onEditText,
}: TranscriptParagraphLineFragmentProps) {
  // Editing needs a clean 1:1 handle on exactly one `transcript_segment` row:
  // a merged row (`isMerged`) draws its text from more than one turn, and a
  // split row (`!isFirstChunkOfGroup || !isFinalChunkOfGroup`) is only part of
  // one turn's text. Both are excluded rather than half-supported.
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState('');
  const [savingEdit, setSavingEdit] = useState(false);
  const [editError, setEditError] = useState<string | null>(null);
  const accentColor =
    typeof color.labelStyle.color === 'string'
      ? color.labelStyle.color
      : 'var(--lumen-text-secondary)';
  const mergedLines = displayLine.lines;
  const isMerged = mergedLines.length > 1;
  // Lines still waiting for a speaker (LUM-0294) join as presentation, not as
  // evidence that one person said them: such a row is corrected line by line,
  // so every line gets its own slice even when none carries ownership spans.
  const waitingMerge = isMerged && mergedLines.every((line) => isAwaitingSpeaker(line.sentence));
  const correctionSentence =
    isMerged && (waitingMerge || mergedLines.some((line) => line.sentence.ownershipSpans))
      ? {
          ...sentence,
          text: mergedLines.map((line) => line.sentence.text).join(''),
          ownershipSpans: mergedLines.flatMap(
            ({ sentence: source }) =>
              source.ownershipSpans ?? [
                {
                  id: source.id,
                  segmentIds: [source.id],
                  turnKey: source.turnKey ?? null,
                  speakerId: source.speakerId,
                  startMs: source.startMs,
                  endMs: source.endMs,
                  text: source.text,
                },
              ]
          ),
        }
      : sentence;
  const lastLine = mergedLines[mergedLines.length - 1] ?? mergedLines[0];
  const lastSentence = lastLine?.sentence ?? sentence;
  // Healed status is a property of any covered turn, not only the first one a
  // merged row happens to be keyed on — a reader seeing one printed line
  // should see the mark if any turn under it was auto-corrected.
  const wasAutoHealed = mergedLines.some((covered) => isAutoHealedSentence(covered.sentence));
  const textClass = transcriptSentenceTextClass({
    isComplete: lastSentence.isComplete,
    isSpeakingNow,
    isPlaybackHighlight,
    isJumpFlash: showJumpFlash,
  });
  const bodyClass = size === 'sm' ? 'text-[13px] leading-[1.55]' : 'text-[15px] leading-[1.55]';
  const formattedTime = formatTime(displayMs);
  // Meta (time, clip export, correction, heal badge) prints once per group,
  // on its first printed row — a merge or a split must not grow duplicate
  // controls that all act on the same turns.
  const showMeta = displayLine.isFirstChunkOfGroup;
  // Only the live tail is still waiting on more words, and only on its group's
  // last row.
  const live = isLiveTail || liveTextRef != null;
  const showCursor = live && displayLine.isFinalChunkOfGroup && !lastSentence.isComplete;
  const editable =
    Boolean(onEditText) &&
    (!sentence.ownershipSpans ||
      (sentence.ownershipSpans.length === 1 &&
        sentence.ownershipSpans[0]?.segmentIds.length === 1)) &&
    !isMerged &&
    displayLine.isFirstChunkOfGroup &&
    displayLine.isFinalChunkOfGroup;

  const startEdit = () => {
    setDraft(displayLine.text);
    setEditError(null);
    setEditing(true);
  };
  const cancelEdit = () => {
    setEditing(false);
    setEditError(null);
  };
  const saveEdit = async () => {
    const next = draft.trim();
    if (!next || savingEdit || !onEditText) return;
    setSavingEdit(true);
    setEditError(null);
    try {
      await onEditText(sentence, next);
      setEditing(false);
    } catch {
      setEditError('Could not save this edit.');
    } finally {
      setSavingEdit(false);
    }
  };

  const singleLineCorrectionControl =
    speakerCorrection && !mixedOwnership(sentence) && showMeta && !isMerged ? (
      <button
        id={`${displayLine.domId}-speaker-correction`}
        type="button"
        aria-haspopup="menu"
        aria-expanded={speakerCorrection.openSentenceId === sentence.id}
        aria-label={`${speakerName}. Change speaker for transcript line ${displayLine.sourceIndex + 1} at ${formattedTime}`}
        title="Change speaker for this line"
        data-transcript-line-correction={displayLine.key}
        onClick={(event) => {
          event.stopPropagation();
          speakerCorrection.onOpen(sentence, event.currentTarget.getBoundingClientRect());
        }}
        className="lumen-transcript-continuation-speaker-action lumen-interactive-hover"
        style={{ color: accentColor }}
      >
        <svg
          width="12"
          height="12"
          viewBox="0 0 16 16"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.5"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden
        >
          <title>Change speaker for this line</title>
          <circle cx="6" cy="5" r="2.25" />
          <path d="M2.5 12c.5-2 1.75-3 3.5-3 1.1 0 2 .35 2.7 1" />
          <path d="m10 11 3-3m0 0v2.5M13 8h-2.5" />
        </svg>
      </button>
    ) : null;

  // A merged row's correction must move every turn it covers
  // (`docs/project/tickets/.../LUM-0233...md`), which only `onOpenBlock`
  // (LUM-0228) can express — it already opens a picker scoped to
  // `[sentence.startMs, endMs)` and restricted to the shared owner, exactly
  // the span this row covers. A surface that has not wired it keeps this row
  // exactly as inert as an unwired header does, rather than opening a picker
  // that can only reach the first of several turns.
  //
  // Not for lines still waiting for a speaker (`waitingMerge`): one click must
  // not give all of them one owner. Each stays correctable through "Correct a
  // part".
  const mergedLineCorrectionControl =
    !mixedOwnership(sentence) &&
    speakerCorrection?.onOpenBlock &&
    showMeta &&
    isMerged &&
    !waitingMerge ? (
      <button
        id={`${displayLine.domId}-speaker-correction`}
        type="button"
        aria-haspopup="menu"
        aria-expanded={
          speakerCorrection.openBlockSentenceId === sentence.id &&
          speakerCorrection.openBlockEndMs === lastSentence.endMs
        }
        aria-label={`${speakerName}. Change speaker for these ${mergedLines.length} lines`}
        title={`Change speaker for these ${mergedLines.length} lines`}
        data-transcript-line-correction={displayLine.key}
        onClick={(event) => {
          const onOpenBlock = speakerCorrection.onOpenBlock;
          if (!onOpenBlock) return;
          event.stopPropagation();
          onOpenBlock(
            { sentence, endMs: lastSentence.endMs, lineCount: mergedLines.length },
            event.currentTarget.getBoundingClientRect()
          );
        }}
        className="lumen-transcript-continuation-speaker-action lumen-interactive-hover"
        style={{ color: accentColor }}
      >
        <svg
          width="12"
          height="12"
          viewBox="0 0 16 16"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.5"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden
        >
          <title>Change speaker for these {mergedLines.length} lines</title>
          <circle cx="6" cy="5" r="2.25" />
          <path d="M2.5 12c.5-2 1.75-3 3.5-3 1.1 0 2 .35 2.7 1" />
          <path d="m10 11 3-3m0 0v2.5M13 8h-2.5" />
        </svg>
      </button>
    ) : null;

  // A line with nothing to act on renders no toolbar, so no margin is kept for
  // one; nor does a line being edited, whose toolbar would sit on its text box
  // (LUM-0302).
  const hasLineActions =
    !editing &&
    Boolean(
      (onExportClip && sentence.isComplete) ||
        editable ||
        singleLineCorrectionControl ||
        mergedLineCorrectionControl
    );

  const meta = showMeta ? (
    <span className="lumen-transcript-paragraph-line-meta">
      {onSeek ? (
        <button
          type="button"
          onClick={() => onSeek()}
          className="lumen-transcript-time lumen-transcript-time--clickable"
          title={isEstimatedTime ? 'Jump to estimated position' : 'Jump to this moment'}
          aria-label={
            isEstimatedTime ? `Jump to estimated position ${formatTime(displayMs)}` : undefined
          }
        >
          {isEstimatedTime ? '≈ ' : ''}
          {formattedTime}
        </button>
      ) : (
        <span
          className="lumen-transcript-time"
          title={isEstimatedTime ? 'Estimated position' : undefined}
        >
          {isEstimatedTime ? '≈ ' : ''}
          {formattedTime}
        </span>
      )}
      {hasLineActions ? (
        <span className="lumen-transcript-line-actions">
          {onExportClip && sentence.isComplete ? (
            <button
              type="button"
              className="lumen-transcript-paragraph-clip-action lumen-interactive-hover rounded px-1"
              style={{ color: 'var(--lumen-text-muted)', lineHeight: 1 }}
              title="Export an audio clip of this moment (±2s)"
              aria-label={`Export audio clip for transcript line ${displayLine.sourceIndex + 1}`}
              onClick={() => onExportClip(sentence)}
            >
              <svg
                width="11"
                height="11"
                viewBox="0 0 16 16"
                fill="none"
                stroke="currentColor"
                strokeWidth="1.6"
                strokeLinecap="round"
                strokeLinejoin="round"
                aria-hidden="true"
              >
                <path d="M8 2v8m0 0 3-3m-3 3L5 7M3 13h10" />
              </svg>
            </button>
          ) : null}
          {editable && !editing ? (
            <button
              type="button"
              className="lumen-transcript-paragraph-clip-action lumen-interactive-hover rounded px-1"
              style={{ color: 'var(--lumen-text-muted)', lineHeight: 1 }}
              title="Edit this line's text"
              aria-label={`Edit text for transcript line ${displayLine.sourceIndex + 1}`}
              onClick={() => startEdit()}
            >
              <svg width="11" height="11" viewBox="0 0 16 16" fill="none" aria-hidden="true">
                <path
                  d="M11.013 1.427a1.75 1.75 0 012.474 0l.086.086a1.75 1.75 0 010 2.474l-8.61 8.61a.75.75 0 01-.38.21l-3 .75a.75.75 0 01-.916-.915l.75-3a.75.75 0 01.21-.38l8.61-8.61z"
                  stroke="currentColor"
                  strokeWidth="1.2"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
              </svg>
            </button>
          ) : null}
          {singleLineCorrectionControl}
          {mergedLineCorrectionControl}
        </span>
      ) : null}
      <span
        className="lumen-transcript-corrected-slot"
        data-visible={wasAutoHealed}
        {...(wasAutoHealed
          ? {
              title:
                'Speaker was auto-corrected — the engine matched this voice to the right speaker',
              'aria-label': `Speaker auto-corrected for transcript line ${displayLine.sourceIndex + 1}`,
            }
          : { 'aria-hidden': true })}
      >
        <span className="lumen-transcript-corrected">
          <svg viewBox="0 0 16 16" fill="none" className="h-3 w-3" aria-hidden>
            <title>Auto-corrected</title>
            <path
              d="M13.5 4.5 6.5 11.5 3 8"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
          </svg>
        </span>
      </span>
    </span>
  ) : (
    // Keeps the two-column grid: a continuation row's text still belongs in
    // the second column, lined up under the meta column above it.
    <span className="lumen-transcript-paragraph-line-meta" aria-hidden="true" />
  );

  return (
    <span
      id={displayLine.domId}
      className={`lumen-transcript-paragraph-line${isNewRow ? ' transcript-row-enter' : ''}`}
      data-transcript-line-key={displayLine.key}
      data-start-ms={sentence.startMs}
      data-end-ms={lastSentence.endMs}
    >
      {meta}
      <span className="sr-only lumen-sr-separator">, </span>
      {editing ? (
        <span className="lumen-transcript-paragraph-line-edit inline-flex w-full flex-col gap-1.5 py-0.5">
          <textarea
            // biome-ignore lint/a11y/noAutofocus: user chose to edit this line, focus is expected
            autoFocus
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                e.stopPropagation();
                cancelEdit();
              }
              if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
                e.preventDefault();
                void saveEdit();
              }
            }}
            rows={2}
            maxLength={4000}
            aria-label={`Edit text for transcript line ${displayLine.sourceIndex + 1}`}
            className={`glass-input w-full rounded-lg px-2 py-1 outline-none focus:glass-input-focus ${bodyClass}`}
            style={{ color: 'var(--lumen-text-primary)' }}
          />
          <span className="inline-flex flex-wrap items-center gap-2 text-[11px]">
            <button
              type="button"
              onClick={() => void saveEdit()}
              disabled={savingEdit || !draft.trim()}
              className="rounded-lg px-2 py-1 font-medium lumen-interactive-hover disabled:opacity-40"
              style={{ color: 'var(--lumen-text-secondary)' }}
            >
              {savingEdit ? 'Saving…' : 'Save'}
            </button>
            <button
              type="button"
              onClick={cancelEdit}
              className="rounded-lg px-2 py-1 font-medium lumen-interactive-hover"
              style={{ color: 'var(--lumen-text-muted)' }}
            >
              Cancel
            </button>
            <span style={{ color: 'var(--lumen-text-muted)' }}>
              ⌘/Ctrl+Enter to save · Esc to cancel
            </span>
            {editError ? (
              <output style={{ color: 'var(--lumen-text-muted)' }}>{editError}</output>
            ) : null}
          </span>
        </span>
      ) : (
        <span className="lumen-transcript-paragraph-line-body">
          {!hasUniformSpeaker(correctionSentence) ? (
            <TranscriptOwnershipControls
              sentence={correctionSentence}
              speakerName={speakerNameForId}
              correction={speakerCorrection}
              formatTime={formatTime}
            />
          ) : null}
          <span className={`lumen-transcript-paragraph-line-text ${bodyClass} ${textClass}`}>
            {liveTextRef ? (
              <span ref={liveTextRef} />
            ) : sentence.ownershipSpans && !hasUniformSpeaker(sentence) ? (
              <TranscriptOwnedText sentence={sentence} speakerName={speakerNameForId} />
            ) : (
              displayLine.text
            )}
            {showCursor ? (
              <span
                className="transcript-cursor ml-0.5 inline-block align-middle"
                aria-hidden="true"
              />
            ) : null}
          </span>
          {/* After the words, not beside the time: in the time column it made
              the live line's words start 23px further right than a finished
              line's, so they jumped when it finished (LUM-0302). */}
          {live && showMeta ? (
            <span className="lumen-pill lumen-pill-live ml-1.5 align-middle text-[9px]">Live</span>
          ) : null}
          {hasUniformSpeaker(correctionSentence) ? (
            <TranscriptOwnershipControls
              sentence={correctionSentence}
              speakerName={speakerNameForId}
              correction={speakerCorrection}
              formatTime={formatTime}
              compactUniform
            />
          ) : null}
        </span>
      )}
    </span>
  );
}

export const TranscriptSentenceRow = memo(TranscriptSentenceRowInner, (prev, next) => {
  return (
    prev.sentence.id === next.sentence.id &&
    prev.sentence.text === next.sentence.text &&
    prev.sentence.ownershipSpans === next.sentence.ownershipSpans &&
    prev.speakerNameForId === next.speakerNameForId &&
    prev.sentence.isComplete === next.sentence.isComplete &&
    prev.sentence.continuesSpeaker === next.sentence.continuesSpeaker &&
    // Re-render when the engine heals this row's speaker so the "corrected"
    // marker appears even if the display name happens to be unchanged (G2).
    prev.sentence.speakerUpdatedAt === next.sentence.speakerUpdatedAt &&
    prev.sentence.speakerUpdateReason === next.sentence.speakerUpdateReason &&
    prev.speakerName === next.speakerName &&
    prev.order === next.order &&
    prev.voiceTag === next.voiceTag &&
    prev.isLatest === next.isLatest &&
    prev.isSpeakingNow === next.isSpeakingNow &&
    prev.isLiveTail === next.isLiveTail &&
    prev.isPlaybackHighlight === next.isPlaybackHighlight &&
    prev.showJumpFlash === next.showJumpFlash &&
    prev.displayMs === next.displayMs &&
    prev.isEstimatedTime === next.isEstimatedTime &&
    prev.liveTextRef === next.liveTextRef &&
    prev.speakerCorrection === next.speakerCorrection &&
    prev.onExportClip === next.onExportClip &&
    prev.isNewRow === next.isNewRow &&
    prev.speakerLabelRevision === next.speakerLabelRevision
  );
});

export function TranscriptStreamingTailRow(props: Omit<TranscriptSentenceRowProps, 'liveTextRef'>) {
  const textRef = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    const el = textRef.current;
    if (!el?.isConnected) return;
    patchTailTextContent(el, props.sentence.text);
  }, [props.sentence.text]);

  return <TranscriptSentenceRow {...props} liveTextRef={textRef} />;
}

export type { TailViewState };
