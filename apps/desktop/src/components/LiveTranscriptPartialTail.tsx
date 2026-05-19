import { type ReactNode, memo } from 'react';
import type { Sentence, SpeakerChrome } from '../lib/transcript.js';
import { useLiveTranscriptPartialLayer } from './LiveTranscriptPartialLayer.js';
import { TranscriptStreamingTailRow } from './TranscriptSentenceRow.js';

export interface LiveTranscriptPartialTailProps {
  speakerName: (speakerId: string | null) => string;
  color: (speakerId: string | null) => SpeakerChrome;
  formatTime: (ms: number) => string;
  speakerMetaTitle: (speakerId: string | null) => string;
  canEditSpeaker: boolean;
  editingSentenceId: string | null;
  onEditSpeaker: (sentenceId: string, speakerId: string | null) => void;
  renderEditControls: (sentence: Sentence) => ReactNode;
}

/** In-flight partial tail — only this subtree re-renders on partial text growth. */
function LiveTranscriptPartialTailInner({
  speakerName,
  color,
  formatTime,
  speakerMetaTitle,
  canEditSpeaker,
  editingSentenceId,
  onEditSpeaker,
  renderEditControls,
}: LiveTranscriptPartialTailProps) {
  const { tail } = useLiveTranscriptPartialLayer();

  if (tail.kind === 'merge') {
    const isEditing = editingSentenceId === tail.base.id;
    return (
      <TranscriptStreamingTailRow
        sentence={{ ...tail.base, text: tail.mergedText, isComplete: false }}
        speakerName={speakerName(tail.base.speakerId)}
        color={color(tail.base.speakerId)}
        displayMs={tail.base.startMs}
        formatTime={formatTime}
        isLatest
        isSpeakingNow
        speakerMetaTitle={speakerMetaTitle(tail.base.speakerId)}
        canEditSpeaker={canEditSpeaker}
        onEditSpeaker={() => onEditSpeaker(tail.base.id, tail.base.speakerId)}
        editControls={isEditing ? renderEditControls(tail.base) : null}
      />
    );
  }

  if (tail.kind === 'append') {
    const s = tail.sentence;
    const isEditing = editingSentenceId === s.id;
    return (
      <TranscriptStreamingTailRow
        sentence={s}
        speakerName={speakerName(s.speakerId)}
        color={color(s.speakerId)}
        displayMs={s.startMs}
        formatTime={formatTime}
        isLatest
        isSpeakingNow
        speakerMetaTitle={speakerMetaTitle(s.speakerId)}
        canEditSpeaker={canEditSpeaker}
        onEditSpeaker={() => onEditSpeaker(s.id, s.speakerId)}
        editControls={isEditing ? renderEditControls(s) : null}
      />
    );
  }

  return null;
}

export const LiveTranscriptPartialTail = memo(LiveTranscriptPartialTailInner);
