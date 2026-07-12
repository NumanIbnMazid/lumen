import { describe, expect, it } from 'vitest';

import {
  type SyncConflictRow,
  conflictGroupKey,
  conflictRowLabel,
  humanConflictTable,
} from './syncConflictTypes.js';

const base: Omit<SyncConflictRow, 'id' | 'meetingId' | 'tableName'> = {
  localVersion: 1,
  remoteVersion: 2,
  observedAt: 0,
};

const fallback = (id: string) => `Meeting ${id.slice(0, 4)}`;

describe('humanConflictTable', () => {
  it('maps known tables and prettifies the rest', () => {
    expect(humanConflictTable('transcript_document')).toBe('Transcript');
    expect(humanConflictTable('voice_profile')).toBe('Voice profile');
    expect(humanConflictTable('some_other_table')).toBe('some other table');
  });
});

describe('conflictGroupKey', () => {
  it('groups transcript conflicts by meeting', () => {
    const row: SyncConflictRow = {
      ...base,
      id: 1,
      meetingId: 'm-1',
      tableName: 'transcript_document',
    };
    expect(conflictGroupKey(row)).toBe('m-1');
  });

  it('groups non-meeting (voice_profile) conflicts by table+rowKey, never colliding on null', () => {
    const a: SyncConflictRow = {
      ...base,
      id: 1,
      meetingId: null,
      tableName: 'voice_profile',
      rowKey: 'p1',
    };
    const b: SyncConflictRow = {
      ...base,
      id: 2,
      meetingId: null,
      tableName: 'voice_profile',
      rowKey: 'p2',
    };
    expect(conflictGroupKey(a)).toBe('voice_profile:p1');
    expect(conflictGroupKey(b)).toBe('voice_profile:p2');
    expect(conflictGroupKey(a)).not.toBe(conflictGroupKey(b));
  });
});

describe('conflictRowLabel', () => {
  it('uses the meeting title (or fallback) for transcript conflicts', () => {
    expect(
      conflictRowLabel(
        {
          ...base,
          id: 1,
          meetingId: 'm-1234',
          tableName: 'transcript_document',
          meetingTitle: 'Weekly sync',
        },
        fallback
      )
    ).toBe('Weekly sync');
    expect(
      conflictRowLabel(
        { ...base, id: 1, meetingId: 'm-1234', tableName: 'transcript_document' },
        fallback
      )
    ).toBe('Meeting m-12');
  });

  it('labels a voice_profile conflict with its entity name, not a meeting fallback', () => {
    expect(
      conflictRowLabel(
        {
          ...base,
          id: 1,
          meetingId: null,
          tableName: 'voice_profile',
          rowKey: 'p1',
          entityTitle: 'Alice',
        },
        fallback
      )
    ).toBe('Voice profile: Alice');
    // No entity title → falls back to the human table name (never a /sessions/ fallback).
    expect(
      conflictRowLabel(
        { ...base, id: 1, meetingId: null, tableName: 'voice_profile', rowKey: 'p1' },
        fallback
      )
    ).toBe('Voice profile');
  });
});
