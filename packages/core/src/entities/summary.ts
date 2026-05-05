import type { MeetingId } from './meeting.js';

export type SummaryId = string & { readonly __brand: 'SummaryId' };

export const SUMMARY_TEMPLATES = [
  'meeting',
  'interview',
  'lecture',
  'standup',
  'brainstorm',
  '1on1',
] as const;
export type SummaryTemplate = (typeof SUMMARY_TEMPLATES)[number];

export interface SummarySection {
  readonly title: string;
  readonly content: string;
}

export interface SummaryTimestamp {
  readonly label: string;
  readonly timeS: number;
}

export interface Summary {
  readonly id: SummaryId;
  readonly meetingId: MeetingId;
  readonly title: string;
  readonly template: SummaryTemplate;
  readonly provider: string;
  readonly sections: SummarySection[];
  readonly actionItems: string[];
  readonly keyTimestamps: SummaryTimestamp[];
  readonly createdAt: number;
}

export function isSummaryTemplate(value: unknown): value is SummaryTemplate {
  return typeof value === 'string' && (SUMMARY_TEMPLATES as readonly string[]).includes(value);
}

let _counter = 0;

export function createSummary(opts: {
  meetingId: MeetingId;
  title: string;
  template: SummaryTemplate;
  provider: string;
  sections: SummarySection[];
  actionItems: string[];
  keyTimestamps: SummaryTimestamp[];
}): Summary {
  return {
    id: `sum_${Date.now()}_${(++_counter).toString().padStart(4, '0')}` as SummaryId,
    meetingId: opts.meetingId,
    title: opts.title,
    template: opts.template,
    provider: opts.provider,
    sections: opts.sections,
    actionItems: opts.actionItems,
    keyTimestamps: opts.keyTimestamps,
    createdAt: Date.now(),
  };
}
