import { describe, expect, it } from 'vitest';
import type { MeetingId } from './meeting.js';
import { type Speaker, type SpeakerId, createSpeaker } from './speaker.js';

const MID = 'meet_1' as MeetingId;

describe('createSpeaker', () => {
  it('assigns a non-empty id', () => {
    expect(createSpeaker({ meetingId: MID, label: 'SPEAKER_00' }).id).toBeTruthy();
  });

  it('two speakers get distinct ids', () => {
    const a = createSpeaker({ meetingId: MID, label: 'SPEAKER_00' });
    const b = createSpeaker({ meetingId: MID, label: 'SPEAKER_01' });
    expect(a.id).not.toBe(b.id);
  });

  it('stores label and meetingId', () => {
    const s = createSpeaker({ meetingId: MID, label: 'SPEAKER_00' });
    expect(s.label).toBe('SPEAKER_00');
    expect(s.meetingId).toBe(MID);
  });

  it('name and voiceProfileId default to undefined', () => {
    const s = createSpeaker({ meetingId: MID, label: 'SPEAKER_00' });
    expect(s.name).toBeUndefined();
    expect(s.voiceProfileId).toBeUndefined();
  });

  it('accepts optional name', () => {
    const s = createSpeaker({ meetingId: MID, label: 'SPEAKER_00', name: 'Alice' });
    expect(s.name).toBe('Alice');
  });

  it('id is branded', () => {
    const s: Speaker = createSpeaker({ meetingId: MID, label: 'X' });
    const id: SpeakerId = s.id;
    expect(typeof id).toBe('string');
  });
});
