import { describe, expect, it } from 'vitest';
import { RECORDING_STATUSES, createRecording, isRecordingStatus } from './recording.js';

describe('createRecording', () => {
  it('assigns a non-empty id', () => {
    const r = createRecording({ meetingId: 'meet_1' as never });
    expect(r.id).toBeTruthy();
  });

  it('sets status to idle', () => {
    const r = createRecording({ meetingId: 'meet_1' as never });
    expect(r.status).toBe('idle');
  });

  it('stores meetingId', () => {
    const r = createRecording({ meetingId: 'abc' as never });
    expect(r.meetingId).toBe('abc');
  });

  it('initialises durationMs to 0', () => {
    const r = createRecording({ meetingId: 'meet_1' as never });
    expect(r.durationMs).toBe(0);
  });

  it('initialises encryptedPath to undefined', () => {
    const r = createRecording({ meetingId: 'meet_1' as never });
    expect(r.encryptedPath).toBeUndefined();
  });
});

describe('isRecordingStatus', () => {
  it.each(RECORDING_STATUSES)('returns true for %s', (status) => {
    expect(isRecordingStatus(status)).toBe(true);
  });

  it('returns false for unknown string', () => {
    expect(isRecordingStatus('broken')).toBe(false);
  });
});
