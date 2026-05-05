import type { MeetingId } from './meeting.js';

export type SpeakerId = string & { readonly __brand: 'SpeakerId' };

export interface Speaker {
  readonly id: SpeakerId;
  readonly meetingId: MeetingId;
  readonly label: string; // e.g. "SPEAKER_00"
  readonly name: string | undefined; // user-assigned
  readonly voiceProfileId: string | undefined;
  readonly createdAt: number;
}

let _counter = 0;

export function createSpeaker(opts: {
  meetingId: MeetingId;
  label: string;
  name?: string;
  voiceProfileId?: string;
}): Speaker {
  return {
    id: `spk_${Date.now()}_${(++_counter).toString().padStart(4, '0')}` as SpeakerId,
    meetingId: opts.meetingId,
    label: opts.label,
    name: opts.name,
    voiceProfileId: opts.voiceProfileId,
    createdAt: Date.now(),
  };
}
