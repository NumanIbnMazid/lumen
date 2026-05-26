import { invoke } from '@tauri-apps/api/core';
import {
  type CSSProperties,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { createPortal } from 'react-dom';
import type { Speaker } from '../hooks/useSpeakers.js';
import { refreshTranscriptDelta } from '../hooks/useTranscript.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';
import type { Sentence } from '../lib/transcript.js';

export interface VoiceLibraryProfileOption {
  id: string;
  name: string;
}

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

export function useVoiceLibraryProfiles(meetingId: string | null): VoiceLibraryProfileOption[] {
  const [rows, setRows] = useState<VoiceLibraryProfileOption[]>([]);
  useEffect(() => {
    if (!meetingId) {
      setRows([]);
      return;
    }
    let cancelled = false;
    // Only show voice library profiles that have been detected in this meeting
    void invoke<VoiceLibraryProfileOption[]>('list_voice_library_profiles_for_meeting', {
      meetingId,
    })
      .then((list) => {
        if (!cancelled) setRows(list ?? []);
      })
      .catch(() => {
        if (!cancelled) setRows([]);
      });
    return () => {
      cancelled = true;
    };
  }, [meetingId]);
  return rows;
}

function speakerDisplayName(s: Speaker): string {
  const name = s.name?.trim();
  if (name) return name;
  return s.label;
}

type PortalProps = {
  target: SpeakerCorrectionAnchor;
  meetingId: string;
  speakers: Speaker[];
  voiceLibraryProfiles: VoiceLibraryProfileOption[];
  onClose: () => void;
};

/** Compact portaled popover — stays open while the transcript list updates. */
export function TranscriptSpeakerCorrectionPortal({
  target,
  meetingId,
  speakers,
  voiceLibraryProfiles,
  onClose,
}: PortalProps) {
  const panelRef = useRef<HTMLDivElement>(null);
  const [busy, setBusy] = useState(false);
  const [newName, setNewName] = useState('');

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [onClose]);

  useLayoutEffect(() => {
    const panel = panelRef.current;
    if (!panel) return;
    const margin = 8;
    const rect = target.anchorRect;
    let top = rect.bottom + 4;
    let left = rect.left;
    const pw = panel.offsetWidth;
    const ph = panel.offsetHeight;
    if (left + pw > window.innerWidth - margin) {
      left = Math.max(margin, window.innerWidth - pw - margin);
    }
    if (top + ph > window.innerHeight - margin) {
      top = Math.max(margin, rect.top - ph - 4);
    }
    panel.style.top = `${top}px`;
    panel.style.left = `${left}px`;
  }, [target.anchorRect]);

  const meetingSpeakerOptions = useMemo(
    () =>
      speakers
        .filter((s) => s.id !== target.currentSpeakerId)
        .map((s) => ({
          id: s.id,
          label: speakerDisplayName(s),
          hint: s.label !== speakerDisplayName(s) ? s.label : undefined,
        })),
    [speakers, target.currentSpeakerId]
  );

  const voiceProfileOptions = useMemo(
    () =>
      voiceLibraryProfiles.map((vp) => ({
        id: vp.id,
        label: vp.name.trim() || 'Unnamed voice',
      })),
    [voiceLibraryProfiles]
  );

  const finish = useCallback(
    (ok: boolean) => {
      setBusy(false);
      if (ok) {
        setNewName('');
        refreshTranscriptDelta(meetingId);
        onClose();
      }
    },
    [meetingId, onClose]
  );

  const assignSpeaker = useCallback(
    async (speakerId: string) => {
      setBusy(true);
      const r = await invokeWithFeedback<void>('assign_sentence_speaker', {
        meeting_id: meetingId,
        meetingId,
        start_ms: target.startMs,
        startMs: target.startMs,
        end_ms: target.endMs,
        endMs: target.endMs,
        speaker_id: speakerId,
        speakerId,
      });
      finish(r.ok);
    },
    [meetingId, target.startMs, target.endMs, finish]
  );

  const assignVoiceProfile = useCallback(
    async (voiceProfileId: string) => {
      setBusy(true);
      const r = await invokeWithFeedback<void>('assign_sentence_to_voice_profile', {
        meeting_id: meetingId,
        meetingId,
        start_ms: target.startMs,
        startMs: target.startMs,
        end_ms: target.endMs,
        endMs: target.endMs,
        voice_profile_id: voiceProfileId,
        voiceProfileId,
      });
      finish(r.ok);
    },
    [meetingId, target.startMs, target.endMs, finish]
  );

  const assignNewName = useCallback(async () => {
    const trimmed = newName.trim();
    if (!trimmed) return;
    setBusy(true);
    const r = await invokeWithFeedback<void>('assign_sentence_range_to_display_name', {
      meeting_id: meetingId,
      meetingId,
      start_ms: target.startMs,
      startMs: target.startMs,
      end_ms: target.endMs,
      endMs: target.endMs,
      display_name: trimmed,
      displayName: trimmed,
    });
    finish(r.ok);
  }, [meetingId, target.startMs, target.endMs, newName, finish]);

  if (typeof document === 'undefined') return null;

  const hasOptions = meetingSpeakerOptions.length > 0 || voiceProfileOptions.length > 0;

  return createPortal(
    <>
      <button
        type="button"
        className="fixed inset-0 z-[200] cursor-default border-0 bg-transparent p-0"
        aria-label="Close speaker menu"
        onClick={onClose}
      />
      <div
        ref={panelRef}
        role="menu"
        className="glass fixed z-[201] max-h-[min(50vh,16rem)] w-[min(15rem,calc(100vw-1rem))] overflow-y-auto rounded-lg border py-1 shadow-lg"
        style={{
          color: 'var(--lumen-text-primary)',
          borderColor: 'var(--lumen-glass-border)',
        }}
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => e.stopPropagation()}
      >
        <p
          className="px-2.5 py-1.5 text-[10px] leading-tight"
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          This line only — use Speakers strip to move a whole voice
        </p>
        {hasOptions && (
          <div className="border-t" style={{ borderColor: 'var(--lumen-glass-border)' }}>
            {meetingSpeakerOptions.map((opt) => (
              <button
                key={`sp-${opt.id}`}
                type="button"
                role="menuitem"
                disabled={busy}
                className="block w-full truncate px-2.5 py-1.5 text-left text-xs lumen-interactive-hover disabled:opacity-50"
                onClick={() => void assignSpeaker(opt.id)}
              >
                {opt.label}
                {opt.hint ? (
                  <span className="ml-1 text-[10px]" style={{ color: 'var(--lumen-text-muted)' }}>
                    ({opt.hint})
                  </span>
                ) : null}
              </button>
            ))}
            {voiceProfileOptions.map((opt) => (
              <button
                key={`vp-${opt.id}`}
                type="button"
                role="menuitem"
                disabled={busy}
                className="block w-full truncate px-2.5 py-1.5 text-left text-xs lumen-interactive-hover disabled:opacity-50"
                onClick={() => void assignVoiceProfile(opt.id)}
              >
                {opt.label}
                <span className="ml-1 text-[10px]" style={{ color: 'var(--lumen-text-muted)' }}>
                  · library
                </span>
              </button>
            ))}
          </div>
        )}
        <div
          className="flex gap-1 border-t px-2 py-1.5"
          style={{ borderColor: 'var(--lumen-glass-border)' }}
        >
          <input
            type="text"
            value={newName}
            disabled={busy}
            placeholder="New person…"
            className="glass-input min-w-0 flex-1 rounded-md px-2 py-1 text-xs"
            style={{ color: 'var(--lumen-text-primary)' }}
            onChange={(e) => setNewName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void assignNewName();
            }}
          />
          <button
            type="button"
            disabled={busy || !newName.trim()}
            className="shrink-0 rounded-md px-2 py-1 text-xs font-medium lumen-interactive-hover disabled:opacity-40"
            style={{
              background: 'color-mix(in srgb, var(--lumen-accent-from) 22%, transparent)',
              color: 'var(--lumen-text-primary)',
            }}
            onClick={() => void assignNewName()}
          >
            Add
          </button>
        </div>
      </div>
    </>,
    document.body
  );
}

type BadgeProps = {
  currentLabel: string;
  badgeStyle: CSSProperties;
  isOpen: boolean;
  onOpen: (anchorRect: DOMRect) => void;
};

export function TranscriptSpeakerCorrectionBadge({
  currentLabel,
  badgeStyle,
  isOpen,
  onOpen,
}: BadgeProps) {
  return (
    <button
      type="button"
      aria-haspopup="menu"
      aria-expanded={isOpen}
      title="Correct speaker for this line"
      onClick={(e) => {
        e.stopPropagation();
        onOpen(e.currentTarget.getBoundingClientRect());
      }}
      className={[
        'lumen-speaker-badge mr-2 inline-flex items-center rounded-md border px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide lumen-interactive-hover',
        isOpen ? 'ring-1 ring-[color-mix(in_srgb,var(--lumen-accent-from)_45%,transparent)]' : '',
      ].join(' ')}
      style={badgeStyle}
    >
      {currentLabel}
      <span className="ml-0.5 text-[8px] font-normal normal-case opacity-70" aria-hidden>
        ▾
      </span>
    </button>
  );
}
