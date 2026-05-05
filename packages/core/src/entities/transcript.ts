import type { MeetingId } from './meeting.js';

export type TranscriptSegmentId = string & { readonly __brand: 'TranscriptSegmentId' };

export interface TranscriptSegment {
  readonly id: TranscriptSegmentId;
  readonly meetingId: MeetingId;
  readonly startMs: number;
  readonly endMs: number;
  readonly text: string;
  readonly language: string | undefined;
  readonly confidence: number | undefined;
  readonly createdAt: number;
}

let _counter = 0;

export function createTranscriptSegment(opts: {
  meetingId: MeetingId;
  startMs: number;
  endMs: number;
  text: string;
  language?: string;
  confidence?: number;
}): TranscriptSegment {
  return {
    id: `seg_${Date.now()}_${(++_counter).toString().padStart(4, '0')}` as TranscriptSegmentId,
    meetingId: opts.meetingId,
    startMs: opts.startMs,
    endMs: opts.endMs,
    text: opts.text,
    language: opts.language,
    confidence: opts.confidence,
    createdAt: Date.now(),
  };
}
