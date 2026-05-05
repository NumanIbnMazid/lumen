export type MeetingId = string & { readonly __brand: 'MeetingId' };

export const MEETING_STATUSES = ['scheduled', 'recording', 'processing', 'done', 'failed'] as const;
export type MeetingStatus = (typeof MEETING_STATUSES)[number];

export interface Meeting {
  readonly id: MeetingId;
  readonly title: string | undefined;
  readonly status: MeetingStatus;
  readonly createdAt: number;
}

export function isMeetingStatus(value: unknown): value is MeetingStatus {
  return typeof value === 'string' && (MEETING_STATUSES as readonly string[]).includes(value);
}

let _counter = 0;

export function createMeeting(opts: { title?: string }): Meeting {
  return {
    id: `meet_${Date.now()}_${(++_counter).toString().padStart(4, '0')}` as MeetingId,
    title: opts.title,
    status: 'scheduled',
    createdAt: Date.now(),
  };
}
