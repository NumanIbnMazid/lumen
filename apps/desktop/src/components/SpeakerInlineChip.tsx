import { useCallback, useEffect, useRef, useState } from 'react';
import type { Speaker } from '../hooks/useSpeakers.js';
import type { VoiceLibraryProfile } from '../hooks/useVoiceLibrary.js';
import { findSpeakerNameCollision, saveSpeakerDisplayName } from '../lib/speakerAssignActions.js';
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
  // SC2: renaming onto an existing speaker/profile name silently merges the two
  // voice identities server-side. Hold the colliding name to confirm the merge
  // instead of doing it silently (mirrors SpeakerQuickPicker).
  const [mergeConfirm, setMergeConfirm] = useState<string | null>(null);
  const [assignOpen, setAssignOpen] = useState(false);
  const [assignAnchor, setAssignAnchor] = useState<DOMRect | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const chipRef = useRef<HTMLButtonElement>(null);
  /**
   * Set only as the field closes, by what closed it: the keyboard or the
   * field's own buttons ask for focus back on the chip; a click elsewhere does
   * not. A flag set earlier (an Enter that hit a name clash) would otherwise
   * outlive its reason.
   */
  const returnFocusRef = useRef(false);

  const openAssignPicker = useCallback((anchor: DOMRect) => {
    setAssignAnchor(anchor);
    setAssignOpen(true);
  }, []);

  useEffect(() => {
    if (editing) {
      inputRef.current?.focus();
    } else if (returnFocusRef.current) {
      // The field and the chip are different elements, so closing the field
      // dropped focus onto the page (LUM-0302). A blur-commit does not ask for
      // this: the reader clicked somewhere else on purpose.
      returnFocusRef.current = false;
      chipRef.current?.focus();
    }
  }, [editing]);

  useEffect(() => {
    if (!editing) setDraft(unidentified ? '' : display);
  }, [display, editing, unidentified]);

  const commit = useCallback(
    async (force = false, returnFocus = false) => {
      const trimmed = draft.trim();
      if (!trimmed || busy) {
        returnFocusRef.current = returnFocus;
        setEditing(false);
        setMergeConfirm(null);
        setDraft(unidentified ? '' : display);
        return;
      }
      // Confirm before silently merging into an existing identity (SC2). `force`
      // bypasses the check once the user has confirmed the merge.
      if (!force) {
        const collision = findSpeakerNameCollision(
          trimmed,
          speaker.id,
          allSpeakers,
          voiceLibraryProfiles
        );
        if (collision) {
          setMergeConfirm(collision); // keep editing; show the confirm row
          return;
        }
      }
      setBusy(true);
      const ok = await saveSpeakerDisplayName(speaker.id, trimmed, meetingId);
      setBusy(false);
      if (ok) {
        returnFocusRef.current = returnFocus;
        setEditing(false);
        setMergeConfirm(null);
        onNamed?.();
      }
    },
    [
      allSpeakers,
      busy,
      draft,
      display,
      meetingId,
      onNamed,
      speaker.id,
      unidentified,
      voiceLibraryProfiles,
    ]
  );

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
          onChange={(e) => {
            setDraft(e.target.value);
            if (mergeConfirm) setMergeConfirm(null);
          }}
          onKeyDown={(e) => {
            if (e.key === 'Enter') {
              // Once focus is back on the chip, the same key press must not
              // activate it and reopen the field (LUM-0302 review).
              e.preventDefault();
              void commit(false, true);
            }
            if (e.key === 'Escape') {
              returnFocusRef.current = true;
              setDraft(unidentified ? '' : display);
              setMergeConfirm(null);
              setEditing(false);
            }
          }}
          // While the merge confirm is showing, blur must NOT re-commit (the user
          // is reaching for the Merge/Cancel buttons — a blur-commit would loop).
          // Nor while a save is in flight: disabling the field blurs it, and that
          // blur would close the field before the save could return focus.
          onBlur={() => {
            if (!mergeConfirm && !busy) void commit();
          }}
        />
        {mergeConfirm ? (
          <span className="ml-1 inline-flex items-center gap-1 whitespace-nowrap text-[11px]">
            <span style={{ color: 'var(--lumen-status-warn-text)' }}>merge “{mergeConfirm}”?</span>
            <button
              type="button"
              disabled={busy}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => void commit(true, true)}
              className="rounded px-1.5 py-0.5 font-semibold text-white disabled:opacity-50"
              style={{
                background:
                  'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
              }}
            >
              Merge
            </button>
            <button
              type="button"
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => {
                returnFocusRef.current = true;
                setDraft(unidentified ? '' : display);
                setMergeConfirm(null);
                setEditing(false);
              }}
              className="rounded border px-1.5 py-0.5 font-medium"
              style={{
                borderColor: 'var(--lumen-popover-border)',
                color: 'var(--lumen-text-primary)',
              }}
            >
              Cancel
            </button>
          </span>
        ) : null}
      </span>
    );
  }

  return (
    <>
      <span
        className={`lumen-speaker-inline-chip group${unidentified ? ' lumen-speaker-inline-chip--unnamed' : ''}`}
      >
        <button
          ref={chipRef}
          type="button"
          className="lumen-speaker-inline-chip-main lumen-interactive-hover"
          // An unnamed chip said nothing about being nameable (LUM-0302): it now
          // carries a pencil and says what a click does.
          {...(unidentified ? { 'aria-label': `Name ${label}` } : {})}
          title={
            unidentified
              ? 'Pick someone in this meeting or the voice library, or type a name'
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
          {unidentified ? (
            <svg
              className="lumen-speaker-inline-name-cue"
              width="11"
              height="11"
              viewBox="0 0 16 16"
              fill="none"
              aria-hidden="true"
            >
              <path
                d="M11.013 1.427a1.75 1.75 0 012.474 0l.086.086a1.75 1.75 0 010 2.474l-8.61 8.61a.75.75 0 01-.38.21l-3 .75a.75.75 0 01-.916-.915l.75-3a.75.75 0 01.21-.38l8.61-8.61z"
                stroke="currentColor"
                strokeWidth="1.2"
                strokeLinecap="round"
                strokeLinejoin="round"
              />
            </svg>
          ) : null}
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
