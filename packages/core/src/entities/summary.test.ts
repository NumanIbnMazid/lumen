import { describe, expect, it } from 'vitest';
import type { MeetingId } from './meeting.js';
import {
  SUMMARY_TEMPLATES,
  type Summary,
  type SummaryId,
  createSummary,
  isSummaryTemplate,
} from './summary.js';

const MID = 'meet_1' as MeetingId;
const BASE = {
  meetingId: MID,
  title: 'Weekly Sync',
  template: 'meeting' as const,
  provider: 'claude',
  sections: [{ title: 'Key Points', content: 'We discussed X.' }],
  actionItems: ['Follow up with team'],
  keyTimestamps: [{ label: 'Intro', timeS: 0 }],
};

describe('createSummary', () => {
  it('assigns a non-empty id', () => {
    expect(createSummary(BASE).id).toBeTruthy();
  });

  it('two summaries get distinct ids', () => {
    expect(createSummary(BASE).id).not.toBe(createSummary(BASE).id);
  });

  it('stores all fields', () => {
    const s = createSummary(BASE);
    expect(s.title).toBe('Weekly Sync');
    expect(s.template).toBe('meeting');
    expect(s.provider).toBe('claude');
    expect(s.sections).toHaveLength(1);
    expect(s.actionItems).toHaveLength(1);
    expect(s.keyTimestamps).toHaveLength(1);
  });

  it('id is branded', () => {
    const s: Summary = createSummary(BASE);
    const id: SummaryId = s.id;
    expect(typeof id).toBe('string');
  });
});

describe('isSummaryTemplate', () => {
  it.each(SUMMARY_TEMPLATES)('returns true for %s', (t) => {
    expect(isSummaryTemplate(t)).toBe(true);
  });

  it('returns false for unknown', () => {
    expect(isSummaryTemplate('podcast')).toBe(false);
  });
});
