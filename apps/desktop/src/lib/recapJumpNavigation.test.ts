import { describe, expect, it } from 'vitest';
import type { SessionRow } from '../hooks/useSessions.js';
import {
  locationStateWithoutRecapJump,
  readRecapJumpMsFromLocationState,
} from './recapJumpNavigation.js';

const minimalSession = (id: string): SessionRow => ({
  id,
  title: null,
  status: 'done',
  createdAt: 0,
  startedAt: null,
  endedAt: null,
  durationMs: null,
  segmentCount: 0,
});

describe('readRecapJumpMsFromLocationState', () => {
  it('returns null for non-objects', () => {
    expect(readRecapJumpMsFromLocationState(null)).toBeNull();
    expect(readRecapJumpMsFromLocationState(undefined)).toBeNull();
    expect(readRecapJumpMsFromLocationState('x')).toBeNull();
  });

  it('floors a valid anchor', () => {
    expect(readRecapJumpMsFromLocationState({ recapJumpMs: 12_345.7 })).toBe(12_345);
  });

  it('rejects invalid anchors', () => {
    expect(readRecapJumpMsFromLocationState({ recapJumpMs: '500' })).toBeNull();
    expect(readRecapJumpMsFromLocationState({ recapJumpMs: -1 })).toBeNull();
    expect(readRecapJumpMsFromLocationState({ recapJumpMs: Number.NaN })).toBeNull();
  });
});

describe('locationStateWithoutRecapJump', () => {
  it('keeps session when stripping recapJumpMs', () => {
    const session = minimalSession('m1');
    expect(locationStateWithoutRecapJump({ session, recapJumpMs: 500 })).toEqual({ session });
  });

  it('returns null when only recapJumpMs remains', () => {
    expect(locationStateWithoutRecapJump({ recapJumpMs: 500 })).toBeNull();
  });
});
