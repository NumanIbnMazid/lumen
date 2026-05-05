import { describe, expect, it } from 'vitest';
import {
  MEETING_STATUSES,
  type Meeting,
  type MeetingId,
  createMeeting,
  isMeetingStatus,
} from './meeting.js';

describe('MeetingId', () => {
  it('createMeeting assigns a non-empty id', () => {
    const m = createMeeting({ title: 'Stand-up' });
    expect(m.id).toBeTruthy();
  });

  it('two meetings get distinct ids', () => {
    const a = createMeeting({ title: 'A' });
    const b = createMeeting({ title: 'B' });
    expect(a.id).not.toBe(b.id);
  });
});

describe('createMeeting', () => {
  it('sets status to scheduled by default', () => {
    const m = createMeeting({ title: 'Demo' });
    expect(m.status).toBe('scheduled');
  });

  it('sets createdAt to a recent timestamp', () => {
    const before = Date.now();
    const m = createMeeting({ title: 'Demo' });
    const after = Date.now();
    expect(m.createdAt).toBeGreaterThanOrEqual(before);
    expect(m.createdAt).toBeLessThanOrEqual(after);
  });

  it('copies optional title', () => {
    const m = createMeeting({ title: 'My Meeting' });
    expect(m.title).toBe('My Meeting');
  });

  it('accepts undefined title', () => {
    const m = createMeeting({});
    expect(m.title).toBeUndefined();
  });
});

describe('isMeetingStatus', () => {
  it.each(MEETING_STATUSES)('returns true for %s', (status) => {
    expect(isMeetingStatus(status)).toBe(true);
  });

  it('returns false for unknown string', () => {
    expect(isMeetingStatus('deleted')).toBe(false);
  });

  it('returns false for non-string', () => {
    expect(isMeetingStatus(42)).toBe(false);
  });
});

describe('Meeting type integrity', () => {
  it('meeting id is branded', () => {
    const m: Meeting = createMeeting({ title: 'T' });
    // TypeScript-only: verify the brand compiles. At runtime just check type.
    const id: MeetingId = m.id;
    expect(typeof id).toBe('string');
  });
});
