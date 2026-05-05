import type { MeetingId } from './meeting.js';

export type RecordingId = string & { readonly __brand: 'RecordingId' };

export const RECORDING_STATUSES = ['idle', 'recording', 'paused', 'stopped', 'failed'] as const;
export type RecordingStatus = (typeof RECORDING_STATUSES)[number];

export interface Recording {
  readonly id: RecordingId;
  readonly meetingId: MeetingId;
  readonly status: RecordingStatus;
  readonly durationMs: number;
  readonly encryptedPath: string | undefined;
  readonly startedAt: number | undefined;
  readonly stoppedAt: number | undefined;
}

export interface RecordingResult {
  readonly meetingId: MeetingId;
  readonly encryptedPath: string;
  readonly durationMs: number;
}

export function isRecordingStatus(value: unknown): value is RecordingStatus {
  return typeof value === 'string' && (RECORDING_STATUSES as readonly string[]).includes(value);
}

let _counter = 0;

export function createRecording(opts: { meetingId: MeetingId }): Recording {
  return {
    id: `rec_${Date.now()}_${(++_counter).toString().padStart(4, '0')}` as RecordingId,
    meetingId: opts.meetingId,
    status: 'idle',
    durationMs: 0,
    encryptedPath: undefined,
    startedAt: undefined,
    stoppedAt: undefined,
  };
}
