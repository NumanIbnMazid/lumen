import { refreshTranscriptDelta } from '../hooks/useTranscript.js';
import { invokeWithFeedback } from './invokeWithFeedback.js';

export type SpeakerAssignTarget =
  | { kind: 'meeting_speaker'; speakerId: string }
  | { kind: 'voice_profile'; voiceProfileId: string }
  | { kind: 'new_name'; displayName: string }
  | { kind: 'reset' };

/** Wire shape of the Rust `LineCorrectionTarget` enum (`speaker_correct_lines`). */
export type LineCorrectionTargetWire =
  | { kind: 'speaker'; speaker_id: string }
  | { kind: 'voice_profile'; voice_profile_id: string }
  | { kind: 'new_name'; display_name: string }
  | { kind: 'reset' };

/** Exported for tests — must stay in lockstep with the Rust serde enum. */
export function toLineCorrectionWire(target: SpeakerAssignTarget): LineCorrectionTargetWire {
  switch (target.kind) {
    case 'meeting_speaker':
      return { kind: 'speaker', speaker_id: target.speakerId };
    case 'voice_profile':
      return { kind: 'voice_profile', voice_profile_id: target.voiceProfileId };
    case 'new_name':
      return { kind: 'new_name', display_name: target.displayName };
    case 'reset':
      return { kind: 'reset' };
  }
}

export async function saveSpeakerDisplayName(
  speakerId: string,
  name: string,
  meetingId: string
): Promise<boolean> {
  const trimmed = name.trim();
  if (!trimmed) return false;
  const r = await invokeWithFeedback<void>('speaker_rename', {
    speaker_id: speakerId,
    speakerId,
    name: trimmed,
  });
  if (r.ok) refreshTranscriptDelta(meetingId);
  return r.ok;
}

/**
 * Detect that renaming a speaker to `name` would collide with an EXISTING named
 * speaker (in this meeting) or voice-library profile — the backend resolves the
 * name via `upsert_voice_profile_by_name`, so a rename to an existing name
 * silently MERGES the two voice identities (LUM-0101 SC2). Returns the colliding
 * display name so the UI can confirm the merge instead of doing it silently, or
 * null when the name is free (or is the current speaker's own name — a no-op).
 * Case-insensitive, whitespace-trimmed.
 */
export function findSpeakerNameCollision(
  name: string,
  currentSpeakerId: string,
  speakers: ReadonlyArray<{ id: string; name?: string | null }>,
  profiles: ReadonlyArray<{ name: string }>
): string | null {
  const norm = name.trim().toLowerCase();
  if (!norm) return null;
  const current = speakers.find((s) => s.id === currentSpeakerId);
  // Re-typing the speaker's own current name is a no-op, not a merge.
  if ((current?.name ?? '').trim().toLowerCase() === norm) return null;
  const speakerHit = speakers.find(
    (s) => s.id !== currentSpeakerId && (s.name ?? '').trim().toLowerCase() === norm
  );
  if (speakerHit?.name) return speakerHit.name;
  const profileHit = profiles.find((p) => p.name.trim().toLowerCase() === norm);
  return profileHit ? profileHit.name : null;
}

export async function applyClusterAssignTarget(
  meetingId: string,
  fromSpeakerId: string,
  target: SpeakerAssignTarget
): Promise<boolean> {
  let r: { ok: boolean };
  if (target.kind === 'meeting_speaker') {
    r = await invokeWithFeedback<void>('speaker_merge', {
      meeting_id: meetingId,
      meetingId,
      from_speaker_id: fromSpeakerId,
      fromSpeakerId,
      to_speaker_id: target.speakerId,
      toSpeakerId: target.speakerId,
    });
  } else if (target.kind === 'voice_profile') {
    r = await invokeWithFeedback<void>('speaker_assign_voice', {
      meeting_id: meetingId,
      meetingId,
      from_speaker_id: fromSpeakerId,
      fromSpeakerId,
      voice_profile_id: target.voiceProfileId,
      voiceProfileId: target.voiceProfileId,
    });
  } else {
    return false;
  }
  if (r.ok) refreshTranscriptDelta(meetingId);
  return r.ok;
}

/**
 * The rows in `[startMs, endMs)` a correction is allowed to move.
 *
 * `undefined` moves whatever the span overlaps — right for a one-row span,
 * whose half-open bounds already spare the touching neighbours. A span
 * covering a whole on-screen block passes the owner instead: a genuinely
 * overlapping row from another speaker sits inside those bounds, and moving it
 * would be the exact defect a correction exists to repair. `null` names the
 * rows the engine attributed to nobody, which is a block a reader often does
 * want to name.
 */
export type LineAssignOwnerRestriction = { currentOwnerId: string | null };

export async function applyLineAssignTarget(
  meetingId: string,
  startMs: number,
  endMs: number,
  target: SpeakerAssignTarget,
  restriction?: LineAssignOwnerRestriction
): Promise<boolean> {
  const wire = toLineCorrectionWire(target);
  const r = await invokeWithFeedback<void>('speaker_correct_lines', {
    meeting_id: meetingId,
    meetingId,
    start_ms: startMs,
    startMs,
    end_ms: endMs,
    endMs,
    target: wire,
    restrict_to_current_owner: restriction !== undefined,
    restrictToCurrentOwner: restriction !== undefined,
    from_speaker_id: restriction?.currentOwnerId ?? null,
    fromSpeakerId: restriction?.currentOwnerId ?? null,
  });
  if (r.ok) refreshTranscriptDelta(meetingId);
  return r.ok;
}
