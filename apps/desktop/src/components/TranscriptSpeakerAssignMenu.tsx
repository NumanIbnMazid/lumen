import type { CSSProperties } from 'react';
import type { Speaker } from '../hooks/useSpeakers.js';
import { useVoiceLibraryProfiles } from '../hooks/useVoiceLibrary.js';
import type { Sentence } from '../lib/transcript.js';
import { SpeakerQuickPicker } from './SpeakerQuickPicker.js';

export type SpeakerCorrectionAnchor = {
  sentenceId: string;
  startMs: number;
  endMs: number;
  currentSpeakerId: string | null;
  anchorRect: DOMRect;
};

export type TranscriptSpeakerCorrectionUi = {
  onOpen: (sentence: Sentence, anchorRect: DOMRect) => void;
  openSentenceId: string | null;
};

type BadgeProps = {
  currentLabel: string;
  labelStyle: CSSProperties;
  isOpen: boolean;
  onOpen: (anchorRect: DOMRect) => void;
};

/** Speaker name on a line — one tap opens the quick picker. */
export function TranscriptSpeakerCorrectionBadge({
  currentLabel,
  labelStyle,
  isOpen,
  onOpen,
}: BadgeProps) {
  const accent =
    typeof labelStyle.color === 'string' ? labelStyle.color : 'var(--lumen-text-secondary)';

  return (
    <button
      type="button"
      aria-haspopup="menu"
      aria-expanded={isOpen}
      aria-label={`${currentLabel}. Change speaker`}
      title="Change speaker"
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
      onClose={onClose}
    />
  );
}
