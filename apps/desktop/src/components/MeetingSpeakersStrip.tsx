import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useMemo, useState } from 'react';
import type { Speaker } from '../hooks/useSpeakers.js';
import { refreshTranscriptDelta } from '../hooks/useTranscript.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';

interface VoiceLibraryProfile {
  id: string;
  name: string;
}

interface MeetingSpeakersStripProps {
  meetingId: string;
  speakers: Speaker[];
  onRenamed?: () => void;
}

/**
 * Speakers strip for the Transcript tab — rename via the name control and
 * reassign the whole diarization cluster via the dropdown beside each name.
 * For one line only, use the speaker badge menu on that transcript line.
 */
export function MeetingSpeakersStrip({
  meetingId,
  speakers,
  onRenamed,
}: MeetingSpeakersStripProps) {
  const [editingSpeakerId, setEditingSpeakerId] = useState<string | null>(null);
  const [speakerName, setSpeakerName] = useState('');
  const [reassignSpeakerId, setReassignSpeakerId] = useState<string | null>(null);
  const [reassignTarget, setReassignTarget] = useState('');
  const [voiceLibraryProfiles, setVoiceLibraryProfiles] = useState<VoiceLibraryProfile[]>([]);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | null = null;
    const load = () => {
      // Only show voice library profiles that have been detected in this meeting
      void invoke<VoiceLibraryProfile[]>('list_voice_library_profiles_for_meeting', { meetingId })
        .then((rows) => {
          if (!cancelled) setVoiceLibraryProfiles(rows ?? []);
        })
        .catch(() => {
          if (!cancelled) setVoiceLibraryProfiles([]);
        });
    };
    load();
    void listen<string>('speaker-updated', ({ payload }) => {
      if (payload === meetingId) load();
    }).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [meetingId]);

  const dropdownVoiceProfiles = useMemo(() => {
    const linked = new Set<string>();
    for (const sp of speakers) {
      if (sp.voice_profile_id) linked.add(sp.voice_profile_id);
    }
    return voiceLibraryProfiles.filter((vp) => !linked.has(vp.id));
  }, [speakers, voiceLibraryProfiles]);

  const submitSpeakerName = useCallback(async () => {
    if (!editingSpeakerId) return;
    const r = await invokeWithFeedback<void>('assign_speaker_name', {
      speaker_id: editingSpeakerId,
      speakerId: editingSpeakerId,
      name: speakerName.trim(),
    });
    if (r.ok) {
      setEditingSpeakerId(null);
      onRenamed?.();
    }
  }, [editingSpeakerId, speakerName, onRenamed]);

  const submitReassign = useCallback(async () => {
    if (!reassignSpeakerId || !reassignTarget) return;
    const fromId = reassignSpeakerId;
    let r: { ok: boolean };
    if (reassignTarget.startsWith('vp:')) {
      const vpId = reassignTarget.slice(3);
      r = await invokeWithFeedback<void>('reassign_meeting_speaker', {
        meeting_id: meetingId,
        meetingId,
        from_speaker_id: fromId,
        fromSpeakerId: fromId,
        voice_profile_id: vpId,
        voiceProfileId: vpId,
      });
    } else {
      r = await invokeWithFeedback<void>('reassign_meeting_speaker', {
        meeting_id: meetingId,
        meetingId,
        from_speaker_id: fromId,
        fromSpeakerId: fromId,
        to_speaker_id: reassignTarget,
        toSpeakerId: reassignTarget,
      });
    }
    if (r.ok) {
      setReassignSpeakerId(null);
      setReassignTarget('');
      refreshTranscriptDelta(meetingId);
    }
  }, [meetingId, reassignSpeakerId, reassignTarget]);

  if (speakers.length === 0) return null;

  return (
    <div className="glass rounded-2xl p-3">
      <p
        className="mb-2 text-[11px] uppercase tracking-wider"
        style={{ color: 'var(--lumen-text-tertiary)' }}
      >
        Speakers
      </p>
      <div className="flex flex-wrap gap-2">
        {speakers.map((s) => {
          const isEditing = editingSpeakerId === s.id;
          const isReassigning = reassignSpeakerId === s.id;
          const otherSpeakers = speakers.filter((o) => o.id !== s.id);
          return (
            <div
              key={s.id}
              className="flex flex-col gap-1.5 rounded-lg border px-2.5 py-1.5"
              style={{
                background: 'var(--lumen-glass-fill)',
                borderColor: 'var(--lumen-glass-border)',
              }}
              title={`Match: ${
                (s.matchSource ?? s.match_source) === 'auto'
                  ? 'Auto'
                  : (s.matchSource ?? s.match_source) === 'manual'
                    ? 'Manual'
                    : 'Unknown'
              }`}
            >
              <div className="flex items-center gap-1.5">
                <span className="text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
                  {s.label}
                </span>
                {isEditing ? (
                  <input
                    // biome-ignore lint/a11y/noAutofocus: user initiated rename flow
                    autoFocus
                    value={speakerName}
                    onChange={(e) => setSpeakerName(e.target.value)}
                    onBlur={() => void submitSpeakerName()}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') void submitSpeakerName();
                      if (e.key === 'Escape') setEditingSpeakerId(null);
                    }}
                    className="glass-input rounded px-2 py-0.5 text-xs outline-none"
                    placeholder="Name"
                    style={{ color: 'var(--lumen-text-primary)' }}
                  />
                ) : (
                  <button
                    type="button"
                    onClick={() => {
                      setEditingSpeakerId(s.id);
                      setSpeakerName(s.name ?? '');
                      setReassignSpeakerId(null);
                    }}
                    className="lumen-interactive-hover rounded px-1.5 py-0.5 text-xs"
                    style={{ color: 'var(--lumen-text-primary)' }}
                    title="Set display name"
                  >
                    {s.name?.trim() || 'Set name'}
                  </button>
                )}
                <button
                  type="button"
                  className="lumen-interactive-hover flex h-6 w-6 items-center justify-center rounded"
                  style={{ color: 'var(--lumen-text-secondary)' }}
                  title="Reassign all lines to another speaker"
                  aria-label={`Reassign ${s.label} to another speaker`}
                  aria-expanded={isReassigning}
                  onClick={() => {
                    setReassignSpeakerId(isReassigning ? null : s.id);
                    setReassignTarget('');
                    setEditingSpeakerId(null);
                  }}
                >
                  <svg
                    className="h-3.5 w-3.5"
                    viewBox="0 0 20 20"
                    fill="currentColor"
                    aria-hidden="true"
                  >
                    <path
                      fillRule="evenodd"
                      d="M5.22 8.22a.75.75 0 0 1 1.06 0L10 11.94l3.72-3.72a.75.75 0 1 1 1.06 1.06l-4.25 4.25a.75.75 0 0 1-1.06 0L5.22 9.28a.75.75 0 0 1 0-1.06Z"
                      clipRule="evenodd"
                    />
                  </svg>
                </button>
              </div>
              {isReassigning && (
                <div className="flex items-center gap-2">
                  <select
                    value={reassignTarget}
                    onChange={(e) => setReassignTarget(e.target.value)}
                    className="glass-input min-w-[8rem] rounded px-2 py-1 text-xs"
                    style={{ color: 'var(--lumen-text-primary)' }}
                  >
                    <option value="">Choose speaker…</option>
                    {otherSpeakers.length > 0 && (
                      <optgroup label="This meeting">
                        {otherSpeakers.map((sp) => (
                          <option key={sp.id} value={sp.id}>
                            {sp.name?.trim() || sp.label}
                          </option>
                        ))}
                      </optgroup>
                    )}
                    {dropdownVoiceProfiles.length > 0 && (
                      <optgroup label="Voice library">
                        {dropdownVoiceProfiles.map((vp) => (
                          <option key={`vp:${vp.id}`} value={`vp:${vp.id}`}>
                            {vp.name}
                          </option>
                        ))}
                      </optgroup>
                    )}
                  </select>
                  <button
                    type="button"
                    className="rounded px-2 py-1 text-xs lumen-interactive-hover"
                    style={{ color: 'var(--lumen-text-secondary)' }}
                    disabled={!reassignTarget}
                    onClick={() => void submitReassign()}
                  >
                    Apply
                  </button>
                  <button
                    type="button"
                    className="rounded px-2 py-1 text-xs lumen-interactive-hover"
                    style={{ color: 'var(--lumen-text-muted)' }}
                    onClick={() => {
                      setReassignSpeakerId(null);
                      setReassignTarget('');
                    }}
                  >
                    Cancel
                  </button>
                </div>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}
