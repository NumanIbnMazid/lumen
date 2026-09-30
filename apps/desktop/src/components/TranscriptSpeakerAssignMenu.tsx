import type { CSSProperties } from 'react';
import { type Speaker, speakerIsProvisional } from '../hooks/useSpeakers.js';
import { useVoiceLibraryProfiles } from '../hooks/useVoiceLibrary.js';
import { speakerIsUnidentified } from '../lib/speakerDisplay.js';
import type { Sentence } from '../lib/transcript.js';
import { SpeakerQuickPicker } from './SpeakerQuickPicker.js';

export type SpeakerCorrectionAnchor = {
  sentenceId: string;
  startMs: number;
  endMs: number;
  currentSpeakerId: string | null;
  anchorRect: DOMRect;
  /**
   * `'block'` when the reader opened this from a paragraph header, so the span
   * covers every row under that header instead of one line.
   */
  scope: 'line' | 'block';
  /**
   * Which control opened it: a line's own speaker button, a paragraph header,
   * or one slice of a line ("Correct a part"). Only a line's own button starts
   * with "every line" ticked — the header promises its own lines, and a slice
   * exists to fix one piece (LUM-0302).
   */
  origin: 'line' | 'block' | 'slice';
  /** Visible rows the span covers, counted by the transcript surface. */
  lineCount: number;
};

export type TranscriptSpeakerCorrectionUi = {
  /** `origin` is `'slice'` from one slice of a line; a line's own button leaves it out. */
  onOpen: (sentence: Sentence, anchorRect: DOMRect, origin?: 'line' | 'slice') => void;
  /**
   * Opened from a paragraph header — the "root" of a block of one speaker's
   * lines. One correction for every row under that header.
   *
   * Optional: a surface that has not wired it keeps the header inert, which is
   * what shipped, rather than rendering a control that does nothing.
   */
  onOpenBlock?: (
    block: { sentence: Sentence; endMs: number; lineCount: number },
    anchorRect: DOMRect
  ) => void;
  openSentenceId: string | null;
  /** First line's id of the block whose header picker is open, if any. */
  openBlockSentenceId?: string | null;
  /**
   * End of that open block's span.
   *
   * The first line's id alone stopped identifying a block once a paragraph's
   * lines could be merged (LUM-0233): a merge group starting on the
   * paragraph's own first line shares `openBlockSentenceId` with the header,
   * so both controls reported `aria-expanded="true"` while only one menu was
   * open. The two spans always differ at the end — the header covers the whole
   * paragraph, the merged line only its own group — so the pair identifies the
   * block exactly.
   */
  openBlockEndMs?: number | null;
};

type BadgeProps = {
  currentLabel: string;
  labelStyle: CSSProperties;
  isOpen: boolean;
  onOpen: (anchorRect: DOMRect) => void;
  /** What the tap will do, for the accessible name and the tooltip. */
  actionLabel?: string;
  /** Extra hover detail the surface already showed on the name itself. */
  metaTitle?: string;
  /**
   * Name this control from its visible text and carry `actionLabel` as the
   * *description* instead.
   *
   * Set it where the control sits inside an element that names something else.
   * A transcript block is named by its header via `aria-labelledby`, and that
   * name is computed by walking the header's subtree — where a descendant's
   * own `aria-label` wins. So an `aria-label` here would make every block in
   * the transcript announce "… Change speaker for all 3 lines here" as part of
   * its name. As a description the wording is still announced on the control
   * itself, after its name and role, which is where it belongs.
   */
  actionAsDescription?: boolean;
};

/** Speaker name on a line or a block header — one tap opens the quick picker. */
export function TranscriptSpeakerCorrectionBadge({
  currentLabel,
  labelStyle,
  isOpen,
  onOpen,
  actionLabel = 'Change speaker',
  metaTitle,
  actionAsDescription = false,
}: BadgeProps) {
  const accent =
    typeof labelStyle.color === 'string' ? labelStyle.color : 'var(--lumen-text-secondary)';

  return (
    <button
      type="button"
      aria-haspopup="menu"
      aria-expanded={isOpen}
      {...(actionAsDescription ? {} : { 'aria-label': `${currentLabel}. ${actionLabel}` })}
      title={metaTitle ? `${metaTitle} — ${actionLabel}` : actionLabel}
      onClick={(e) => {
        e.stopPropagation();
        onOpen(e.currentTarget.getBoundingClientRect());
      }}
      className={[
        'lumen-transcript-speaker-name lumen-interactive-hover',
        isOpen ? 'lumen-transcript-speaker-name--open' : '',
      ]
        .filter(Boolean)
        .join(' ')}
      style={{ color: accent }}
    >
      {currentLabel}
    </button>
  );
}

type PortalProps = {
  target: SpeakerCorrectionAnchor;
  meetingId: string;
  speakers: Speaker[];
  onClose: () => void;
};

export function TranscriptSpeakerCorrectionPortal({
  target,
  meetingId,
  speakers,
  onClose,
}: PortalProps) {
  const voiceLibraryProfiles = useVoiceLibraryProfiles();

  return (
    <SpeakerQuickPicker
      scope="line"
      meetingId={meetingId}
      startMs={target.startMs}
      endMs={target.endMs}
      currentSpeakerId={target.currentSpeakerId}
      anchorRect={target.anchorRect}
      speakers={speakers}
      voiceLibraryProfiles={voiceLibraryProfiles}
      lineCount={target.lineCount}
      // Even one row can overlap another voice. Null explicitly restricts
      // an unidentified selection to rows that still have no owner.
      restrictToOwner
      initialApplyToWholeSpeaker={
        target.origin === 'line' && isNumberedUnnamed(speakers, target.currentSpeakerId)
      }
      onClose={onClose}
    />
  );
}

/**
 * A numbered voice with no name yet ("Speaker 3"), as opposed to a named person
 * or a line nobody owns. Naming such a speaker from one of their lines almost
 * always means all of their lines, so the picker starts with that ticked.
 */
function isNumberedUnnamed(speakers: Speaker[], speakerId: string | null): boolean {
  const current = speakerId ? speakers.find((s) => s.id === speakerId) : undefined;
  return current !== undefined && speakerIsUnidentified(current) && !speakerIsProvisional(current);
}
