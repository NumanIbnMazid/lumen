import { type WheelEvent, useMemo } from 'react';
import { Link } from 'react-router-dom';
import type { Speaker } from '../hooks/useSpeakers.js';
import { useStickySpeakerNumbering } from '../hooks/useStickySpeakerNumbering.js';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { useVoiceLibraryProfiles } from '../hooks/useVoiceLibrary.js';
import { speakerCaptionName, speakerNumberingOrder } from '../lib/speakerDisplay.js';
import { speakersNeedingReview } from '../lib/speakerRepairQueue.js';
import { snippetWindowForSpeaker } from '../lib/speakerSnippetWindow.js';
import { speakerColor } from '../lib/transcript.js';
import { SpeakerInlineChip } from './SpeakerInlineChip.js';
import { SpeakerSnippetButton } from './SpeakerSnippetButton.js';

/** No custom names in the repair queue — labels are the stable "Speaker N". */
const EMPTY_NAME_MAP: Map<string, string> = new Map();

interface SpeakerManagementPanelProps {
  meetingId: string;
  speakers: Speaker[];
  onRenamed?: () => void;
  /** Tighter layout for Pulse transcript panel. */
  compact?: boolean;
  /** Final transcript segments — enables the repair-queue "listen" ▶ control. */
  segments?: readonly TranscriptSegment[];
}

function scrollRailSideways(event: WheelEvent<HTMLDivElement>) {
  const rail = event.currentTarget;
  if (rail.scrollWidth <= rail.clientWidth || Math.abs(event.deltaY) <= Math.abs(event.deltaX)) {
    return;
  }
  rail.scrollLeft += event.deltaY;
}

export function SpeakerManagementPanel({
  meetingId,
  speakers,
  onRenamed,
  compact = false,
  segments,
}: SpeakerManagementPanelProps) {
  const voiceLibraryProfiles = useVoiceLibraryProfiles();
  // The SAME sticky order every live surface uses, not a fresh sort.
  // `speakerNumberingOrder` is `stableSpeakerOrder`, so the base list agrees;
  // what differs is stickiness. Sorting afresh here renumbered people whenever
  // a backend fork/merge/evidence-filter reordered the snapshot, while the
  // transcript kept the old numbering — so this panel showed a different
  // "Speaker N" AND a different colour for the same person than the rows did
  // (owner report, 2026-08-07). The palette index is derived from this order,
  // which is why the mismatch shows up as a colour before a number.
  const speakerOrder = useStickySpeakerNumbering(
    meetingId,
    useMemo(() => speakerNumberingOrder(speakers), [speakers])
  );
  // Low-confidence repair queue (LUM-0034 phase E): voices the engine left
  // unidentified, surfaced up top so they can be named in one place.
  const needsReview = useMemo(() => speakersNeedingReview(speakers), [speakers]);
  const unnamedCount = needsReview.length;

  if (speakers.length === 0) {
    return null;
  }

  return (
    <div className={compact ? 'min-w-0' : 'rounded-lg px-1 py-1.5'} aria-label="Speakers">
      {!compact ? (
        <div className="mb-2 flex items-center justify-between gap-2 px-1">
          <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
            {unnamedCount > 0
              ? 'Click a speaker to assign or name — applies to every line from that voice'
              : 'Click a name to rename'}
          </p>
          <Link
            to="/voices-library"
            className="shrink-0 text-[11px] lumen-interactive-hover"
            style={{ color: 'var(--lumen-text-tertiary)' }}
          >
            Voices
          </Link>
        </div>
      ) : null}

      {!compact && needsReview.length > 0 ? (
        <div
          className="mb-2 pl-2"
          style={{ borderLeft: '2px solid var(--lumen-text-tertiary)' }}
          aria-label="Voices needing a name"
        >
          <p
            className="mb-1 text-[11px] font-medium"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            {needsReview.length === 1
              ? '1 voice needs a name'
              : `${needsReview.length} voices need a name`}
          </p>
          <div className="flex flex-wrap gap-1.5">
            {needsReview.map((speaker) => {
              const window = segments ? snippetWindowForSpeaker(segments, speaker.id) : null;
              return (
                <div key={`review-${speaker.id}`} className="flex items-center gap-0.5">
                  <SpeakerInlineChip
                    meetingId={meetingId}
                    speaker={speaker}
                    speakerOrder={speakerOrder}
                    color={speakerColor(speaker.id, speakerOrder)}
                    allSpeakers={speakers}
                    voiceLibraryProfiles={voiceLibraryProfiles}
                    {...(onRenamed ? { onNamed: onRenamed } : {})}
                  />
                  {window ? (
                    <SpeakerSnippetButton
                      meetingId={meetingId}
                      window={window}
                      speakerLabel={speakerCaptionName(speaker.id, EMPTY_NAME_MAP, speakerOrder)}
                    />
                  ) : null}
                </div>
              );
            })}
          </div>
        </div>
      ) : null}

      {/* Compact: one row that scrolls sideways (a mouse wheel scrolls it too) instead of wrapping,
          so the transcript's header row keeps one height however many people spoke (LUM-0302). */}
      <div
        className={compact ? 'lumen-chip-rail flex gap-1.5' : 'flex flex-wrap gap-1.5'}
        onWheel={compact ? scrollRailSideways : undefined}
      >
        {speakers.map((speaker) => (
          <SpeakerInlineChip
            key={speaker.id}
            meetingId={meetingId}
            speaker={speaker}
            speakerOrder={speakerOrder}
            color={speakerColor(speaker.id, speakerOrder)}
            allSpeakers={speakers}
            voiceLibraryProfiles={voiceLibraryProfiles}
            {...(onRenamed ? { onNamed: onRenamed } : {})}
          />
        ))}
      </div>
    </div>
  );
}
