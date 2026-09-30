import { useState } from 'react';
import type { Sentence } from '../lib/transcript.js';
import { hasUniformSpeaker } from '../lib/transcriptReading.js';
import type { TranscriptSpeakerCorrectionUi } from './TranscriptSpeakerAssignMenu.js';

export function mixedOwnership(sentence: Sentence): boolean {
  const spans = sentence.ownershipSpans;
  return Boolean(spans?.some((span) => span.speakerId !== spans[0]?.speakerId));
}

export function TranscriptOwnedText({
  sentence,
  speakerName,
}: {
  sentence: Sentence;
  speakerName?: ((id: string | null) => string) | undefined;
}) {
  if (!mixedOwnership(sentence)) return <>{sentence.text}</>;
  return (
    <>
      {sentence.ownershipSpans?.map((span) => (
        <span
          key={span.id}
          data-speaker-id={span.speakerId ?? ''}
          title={speakerName?.(span.speakerId) ?? 'Unidentified speaker'}
          className="decoration-dotted underline decoration-[var(--lumen-text-muted)] underline-offset-4"
        >
          {span.text}
        </span>
      ))}
    </>
  );
}

/** Labels sit outside transcript text. Each correction targets its real slice. */
export function TranscriptOwnershipControls({
  sentence,
  speakerName,
  correction,
  formatTime,
  compactUniform = false,
}: {
  sentence: Sentence;
  speakerName?: ((id: string | null) => string) | undefined;
  correction?: TranscriptSpeakerCorrectionUi | undefined;
  formatTime: (ms: number) => string;
  compactUniform?: boolean;
}) {
  const [expanded, setExpanded] = useState(false);
  if (!sentence.ownershipSpans) return null;
  // One owner for every slice — named or not — means the heading already says
  // what a chip row would repeat ("Unknown speaker · 00:04" under
  // "Unknown speaker 00:04", LUM-0294). Slices stay reachable for correction.
  const compact = compactUniform && hasUniformSpeaker(sentence);
  // A line of one slice has no part to correct apart from the whole line, and
  // the line's own speaker control already changes that. Offering it anyway put
  // "Correct a part" under every saved line (LUM-0302).
  if (compact && (!correction || sentence.ownershipSpans.length < 2)) return null;
  const toggle = compact ? (
    <button
      type="button"
      className="lumen-interactive-hover rounded px-1 text-[12px] focus-visible:outline focus-visible:outline-2 focus-visible:outline-[var(--lumen-accent-from)]"
      style={{ color: 'var(--lumen-text-secondary)' }}
      aria-label="Correct part of this turn"
      aria-expanded={expanded}
      onClick={() => setExpanded((value) => !value)}
    >
      {expanded ? 'Hide speaker details' : 'Correct a part'}
    </button>
  ) : null;
  if (compact && !expanded) return <span className="block pt-1">{toggle}</span>;
  return (
    <span>
      {toggle}
      <span
        className="mb-1 flex h-6 flex-nowrap items-center gap-1 overflow-x-auto"
        aria-label="Speakers in this caption"
      >
        {sentence.ownershipSpans?.map((span) => {
          const label = speakerName?.(span.speakerId) ?? 'Unidentified speaker';
          return (
            <button
              key={span.id}
              type="button"
              disabled={!correction}
              className="lumen-pill lumen-interactive-hover shrink-0 text-[10px]"
              aria-label={`Correct ${label} at ${formatTime(span.startMs)}: ${span.text.trim()}`}
              title={span.text.trim()}
              onClick={(event) =>
                correction?.onOpen(
                  {
                    id: span.id,
                    turnKey: span.turnKey,
                    speakerId: span.speakerId,
                    startMs: span.startMs,
                    endMs: span.endMs,
                    text: span.text.trim(),
                    speakerUpdatedAt: sentence.speakerUpdatedAt,
                    speakerUpdateReason: sentence.speakerUpdateReason,
                    isComplete: true,
                  },
                  event.currentTarget.getBoundingClientRect(),
                  'slice'
                )
              }
            >
              {label} · {formatTime(span.startMs)}
            </button>
          );
        })}
      </span>
    </span>
  );
}
