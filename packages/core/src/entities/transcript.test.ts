import { describe, expect, it } from 'vitest';
import type { MeetingId } from './meeting.js';
import {
  type TranscriptSegment,
  type TranscriptSegmentId,
  createTranscriptSegment,
} from './transcript.js';

const MEETING_ID = 'meet_test' as MeetingId;

describe('createTranscriptSegment', () => {
  it('assigns a non-empty id', () => {
    const s = createTranscriptSegment({
      meetingId: MEETING_ID,
      startMs: 0,
      endMs: 3000,
      text: 'Hello',
    });
    expect(s.id).toBeTruthy();
  });

  it('two segments get distinct ids', () => {
    const a = createTranscriptSegment({
      meetingId: MEETING_ID,
      startMs: 0,
      endMs: 1000,
      text: 'a',
    });
    const b = createTranscriptSegment({
      meetingId: MEETING_ID,
      startMs: 0,
      endMs: 1000,
      text: 'b',
    });
    expect(a.id).not.toBe(b.id);
  });

  it('stores all required fields', () => {
    const s = createTranscriptSegment({
      meetingId: MEETING_ID,
      startMs: 1000,
      endMs: 4000,
      text: 'Hello world',
      language: 'en',
      confidence: 0.95,
    });
    expect(s.meetingId).toBe(MEETING_ID);
    expect(s.startMs).toBe(1000);
    expect(s.endMs).toBe(4000);
    expect(s.text).toBe('Hello world');
    expect(s.language).toBe('en');
    expect(s.confidence).toBe(0.95);
  });

  it('language and confidence default to undefined', () => {
    const s = createTranscriptSegment({
      meetingId: MEETING_ID,
      startMs: 0,
      endMs: 1000,
      text: 'Hi',
    });
    expect(s.language).toBeUndefined();
    expect(s.confidence).toBeUndefined();
  });

  it('id is branded as TranscriptSegmentId', () => {
    const s: TranscriptSegment = createTranscriptSegment({
      meetingId: MEETING_ID,
      startMs: 0,
      endMs: 1000,
      text: 'x',
    });
    const id: TranscriptSegmentId = s.id;
    expect(typeof id).toBe('string');
  });
});
