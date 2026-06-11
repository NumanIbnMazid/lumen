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

export async function applyLineAssignTarget(
  meetingId: string,
  startMs: number,
  endMs: number,
  target: SpeakerAssignTarget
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
  });
  if (r.ok) refreshTranscriptDelta(meetingId);
  return r.ok;
}
