import { useCallback, useEffect, useRef, useState } from 'react';
import type { Speaker } from '../hooks/useSpeakers.js';
import type { VoiceLibraryProfile } from '../hooks/useVoiceLibrary.js';
import { saveSpeakerDisplayName } from '../lib/speakerAssignActions.js';
import {
  speakerChipLabel,
  speakerDisplayName,
  speakerIsUnidentified,
  speakerMatchStatus,
} from '../lib/speakerDisplay.js';
import type { SpeakerChrome } from '../lib/transcript.js';
import { SpeakerAvatar } from './SpeakerAvatar.js';
import { SpeakerQuickPicker } from './SpeakerQuickPicker.js';

interface SpeakerInlineChipProps {
  meetingId: string;
  speaker: Speaker;
  speakerOrder: string[];
  color: SpeakerChrome;
  allSpeakers: Speaker[];
  voiceLibraryProfiles: VoiceLibraryProfile[];
  onNamed?: () => void;
}

export function SpeakerInlineChip({
  meetingId,
  speaker,
  speakerOrder,
  color,
  allSpeakers,
  voiceLibraryProfiles,
  onNamed,
}: SpeakerInlineChipProps) {
  const unidentified = speakerIsUnidentified(speaker);
  const label = speakerChipLabel(speaker, speakerOrder);
  const display = speakerDisplayName(speaker);
  const accent =
    typeof color.labelStyle.color === 'string'
      ? color.labelStyle.color
      : 'var(--lumen-text-secondary)';

  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(unidentified ? '' : display);
  const [busy, setBusy] = useState(false);
  const [assignOpen, setAssignOpen] = useState(false);
  const [assignAnchor, setAssignAnchor] = useState<DOMRect | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  const openAssignPicker = useCallback((anchor: DOMRect) => {
    setAssignAnchor(anchor);
    setAssignOpen(true);
  }, []);

  useEffect(() => {
    if (editing) inputRef.current?.focus();
  }, [editing]);

  useEffect(() => {
    if (!editing) setDraft(unidentified ? '' : display);
  }, [display, editing, unidentified]);

  const commit = useCallback(async () => {
    const trimmed = draft.trim();
    if (!trimmed || busy) {
      setEditing(false);
      setDraft(unidentified ? '' : display);
      return;
    }
    setBusy(true);
    const ok = await saveSpeakerDisplayName(speaker.id, trimmed, meetingId);
    setBusy(false);
    if (ok) {
      setEditing(false);
      onNamed?.();
    }
  }, [busy, draft, display, meetingId, onNamed, speaker.id, unidentified]);

  if (editing) {
    return (
      <span
        className={`lumen-speaker-inline-field${unidentified ? ' lumen-speaker-inline-field--unnamed' : ''}`}
        style={{ borderColor: accent }}
      >
        <span className="lumen-speaker-inline-dot" style={{ background: accent }} aria-hidden />
        <input
          ref={inputRef}
          type="text"
          value={draft}
          disabled={busy}
          placeholder={unidentified ? `${label}…` : 'Rename…'}
          aria-label={unidentified ? `Name ${label}` : `Rename ${display}`}
          className="min-w-0 flex-1 bg-transparent text-sm outline-none"
          style={{ color: 'var(--lumen-text-primary)' }}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') void commit();
            if (e.key === 'Escape') {
              setDraft(unidentified ? '' : display);
              setEditing(false);
            }
          }}
          onBlur={() => void commit()}
        />
      </span>
    );
  }

  return (
    <>
      <span
        className={`lumen-speaker-inline-chip group${unidentified ? ' lumen-speaker-inline-chip--unnamed' : ''}`}
      >
        <button
          type="button"
          className="lumen-speaker-inline-chip-main lumen-interactive-hover"
          title={
            unidentified
              ? `Assign ${label} to someone in this meeting or voice library`
              : `Rename ${display}`
          }
          onClick={(e) => {
            if (unidentified) {
              openAssignPicker(e.currentTarget.getBoundingClientRect());
              return;
            }
            setDraft(display);
            setEditing(true);
          }}
        >
          <SpeakerAvatar
            name={label}
            speakerId={speaker.id}
            order={speakerOrder}
            size={18}
            status={speakerMatchStatus(speaker)}
          />
          <span
            className={`truncate font-semibold ${unidentified ? 'text-xs' : 'text-sm'}`}
            style={{ color: accent }}
          >
            {label}
          </span>
        </button>
        {!unidentified ? (
          <button
            type="button"
            className="lumen-speaker-inline-more lumen-interactive-hover opacity-0 group-hover:opacity-100 group-focus-within:opacity-100"
            aria-label="Change speaker for all their lines"
            title="Reassign to someone else"
            onClick={(e) => {
              openAssignPicker(e.currentTarget.getBoundingClientRect());
            }}
          >
            ⋯
          </button>
        ) : null}
      </span>
      {assignOpen && assignAnchor ? (
        <SpeakerQuickPicker
          scope="cluster"
          meetingId={meetingId}
          fromSpeakerId={speaker.id}
          anchorRect={assignAnchor}
          speakers={allSpeakers}
          voiceLibraryProfiles={voiceLibraryProfiles}
          onClose={() => setAssignOpen(false)}
          {...(onNamed ? { onAssigned: onNamed } : {})}
        />
      ) : null}
    </>
  );
}
