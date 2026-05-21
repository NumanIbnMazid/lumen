import { describe, expect, it } from 'vitest';

import { countConflictSessions } from './useSyncConflictResolution.js';

describe('countConflictSessions', () => {
  it('counts unique meeting ids', () => {
    expect(
      countConflictSessions([
        {
          id: 1,
          meetingId: 'a',
          tableName: 'transcript_document',
          localVersion: 1,
          remoteVersion: 1,
          observedAt: 0,
        },
        {
          id: 2,
          meetingId: 'a',
          tableName: 'transcript_document',
          localVersion: 1,
          remoteVersion: 1,
          observedAt: 0,
        },
        {
          id: 3,
          meetingId: 'b',
          tableName: 'transcript_document',
          localVersion: 1,
          remoteVersion: 1,
          observedAt: 0,
        },
      ])
    ).toBe(2);
  });
});
