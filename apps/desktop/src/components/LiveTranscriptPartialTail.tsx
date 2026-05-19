import { memo } from 'react';
import type { SpeakerChrome } from '../lib/transcript.js';
import { useLiveTranscriptPartialLayer } from './LiveTranscriptPartialLayer.js';
import { TranscriptStreamingTailRow } from './TranscriptSentenceRow.js';

export interface LiveTranscriptPartialTailProps {
  speakerName: (speakerId: string | null) => string;
  color: (speakerId: string | null) => SpeakerChrome;
  formatTime: (ms: number) => string;
  speakerMetaTitle: (speakerId: string | null) => string;
}

/** In-flight partial tail — only this subtree re-renders on partial text growth. */
function LiveTranscriptPartialTailInner({
  speakerName,
  color,
  formatTime,
  speakerMetaTitle,
}: LiveTranscriptPartialTailProps) {
  const { tail } = useLiveTranscriptPartialLayer();

  if (tail.kind === 'merge') {
    return (
      <TranscriptStreamingTailRow
        key={`merge:${tail.base.id}`}
        sentence={{ ...tail.base, text: tail.mergedText, isComplete: false }}
        speakerName={speakerName(tail.base.speakerId)}
        color={color(tail.base.speakerId)}
        displayMs={tail.base.startMs}
        formatTime={formatTime}
        isLatest
        isSpeakingNow
        speakerMetaTitle={speakerMetaTitle(tail.base.speakerId)}
      />
    );
  }

  if (tail.kind === 'append') {
    const s = tail.sentence;
    return (
      <TranscriptStreamingTailRow
        key={s.id}
        sentence={s}
        speakerName={speakerName(s.speakerId)}
        color={color(s.speakerId)}
        displayMs={s.startMs}
        formatTime={formatTime}
        isLatest
        isSpeakingNow
        speakerMetaTitle={speakerMetaTitle(s.speakerId)}
      />
    );
  }

  return null;
}

export const LiveTranscriptPartialTail = memo(LiveTranscriptPartialTailInner);
