import { describe, expect, it } from 'vitest';
import { fallbackMeetingTitle } from './meetingTitle.js';

describe('fallbackMeetingTitle', () => {
  it('uses first 8 chars after stripping dashes', () => {
    expect(fallbackMeetingTitle('aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee')).toBe('Session-aaaaaaaa');
  });

  it('handles id without dashes', () => {
    expect(fallbackMeetingTitle('0123456789abcdef')).toBe('Session-01234567');
  });

  it('truncates to 8 chars when shorter hex strip', () => {
    expect(fallbackMeetingTitle('ab')).toBe('Session-ab');
  });

  it('falls back to slice when stripping dashes yields empty', () => {
    // "Session-" + "----" → five consecutive hyphens after "Session"
    expect(fallbackMeetingTitle('----')).toBe('Session-----');
  });

  it('returns Session when id empty after trimming logic edge', () => {
    expect(fallbackMeetingTitle('')).toBe('Session');
  });
});
