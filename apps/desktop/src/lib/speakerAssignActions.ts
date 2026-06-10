import { refreshTranscriptDelta } from '../hooks/useTranscript.js';
import { invokeWithFeedback } from './invokeWithFeedback.js';

export type SpeakerAssignTarget =
  | { kind: 'meeting_speaker'; speakerId: string }
  | { kind: 'voice_profile'; voiceProfileId: string }
  | { kind: 'new_name'; displayName: string }
  | { kind: 'reset' };

export async function saveSpeakerDisplayName(
  speakerId: string,
  name: string,
  meetingId: string
): Promise<boolean> {
  const trimmed = name.trim();
  if (!trimmed) return false;
  const r = await invokeWithFeedback<void>('assign_speaker_name', {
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
    r = await invokeWithFeedback<void>('reassign_meeting_speaker', {
      meeting_id: meetingId,
      meetingId,
      from_speaker_id: fromSpeakerId,
      fromSpeakerId,
      to_speaker_id: target.speakerId,
      toSpeakerId: target.speakerId,
    });
  } else if (target.kind === 'voice_profile') {
    r = await invokeWithFeedback<void>('reassign_meeting_speaker', {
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
  let r: { ok: boolean };
  if (target.kind === 'meeting_speaker') {
    r = await invokeWithFeedback<void>('assign_sentence_speaker', {
      meeting_id: meetingId,
      meetingId,
      start_ms: startMs,
      startMs,
      end_ms: endMs,
      endMs,
      speaker_id: target.speakerId,
      speakerId: target.speakerId,
    });
  } else if (target.kind === 'voice_profile') {
    r = await invokeWithFeedback<void>('assign_sentence_to_voice_profile', {
      meeting_id: meetingId,
      meetingId,
      start_ms: startMs,
      startMs,
      end_ms: endMs,
      endMs,
      voice_profile_id: target.voiceProfileId,
      voiceProfileId: target.voiceProfileId,
    });
  } else if (target.kind === 'new_name') {
    r = await invokeWithFeedback<void>('assign_sentence_range_to_display_name', {
      meeting_id: meetingId,
      meetingId,
      start_ms: startMs,
      startMs,
      end_ms: endMs,
      endMs,
      display_name: target.displayName,
      displayName: target.displayName,
    });
  } else if (target.kind === 'reset') {
    r = await invokeWithFeedback<void>('assign_sentence_speaker', {
      meeting_id: meetingId,
      meetingId,
      start_ms: startMs,
      startMs,
      end_ms: endMs,
      endMs,
      speaker_id: null,
      speakerId: null,
    });
  } else {
    return false;
  }
  if (r.ok) refreshTranscriptDelta(meetingId);
  return r.ok;
}
