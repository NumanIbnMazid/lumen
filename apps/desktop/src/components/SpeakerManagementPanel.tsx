import { useMemo } from 'react';
import { Link } from 'react-router-dom';
import type { Speaker } from '../hooks/useSpeakers.js';
import { useVoiceLibraryProfiles } from '../hooks/useVoiceLibrary.js';
import { speakerIsUnidentified } from '../lib/speakerDisplay.js';
import { stableSpeakerOrder } from '../lib/speakerDisplay.js';
import { speakerColor } from '../lib/transcript.js';
import { SpeakerInlineChip } from './SpeakerInlineChip.js';

interface SpeakerManagementPanelProps {
  meetingId: string;
  speakers: Speaker[];
  onRenamed?: () => void;
  /** Tighter layout for Pulse transcript panel. */
  compact?: boolean;
}

export function SpeakerManagementPanel({
  meetingId,
  speakers,
  onRenamed,
  compact = false,
}: SpeakerManagementPanelProps) {
  const voiceLibraryProfiles = useVoiceLibraryProfiles();
  const speakerOrder = useMemo(() => stableSpeakerOrder(speakers), [speakers]);
  const unnamedCount = useMemo(
    () => speakers.filter((s) => speakerIsUnidentified(s)).length,
    [speakers]
  );

  if (speakers.length === 0) {
    return null;
  }

  return (
    <div className={compact ? 'px-1 py-1' : 'rounded-lg px-1 py-1.5'} aria-label="Speakers">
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
      ) : unnamedCount > 0 ? (
        <p className="mb-1.5 px-1 text-[10px]" style={{ color: 'var(--lumen-text-muted)' }}>
          Assign or name speakers below
        </p>
      ) : null}

      <div className="flex flex-wrap gap-1.5">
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
