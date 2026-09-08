import { describe, expect, it } from 'vitest';
import { speakerIdentitySourcePatch } from './speaker-identity-patch.js';

describe('speaker diarization form patches', () => {
  it.each(['local', 'vendor'] as const)(
    'clears a previous %s without resetting other fields',
    (mode) => {
      expect(speakerIdentitySourcePatch('', mode)).toEqual({ speakerIdentitySource: null });
    }
  );
  it('leaves new and already inherited blank selections unset', () => {
    expect(speakerIdentitySourcePatch('')).toEqual({});
    expect(speakerIdentitySourcePatch('', null)).toEqual({});
  });
  it.each(['local', 'vendor'] as const)('sends explicit %s choices', (mode) => {
    expect(speakerIdentitySourcePatch(mode)).toEqual({ speakerIdentitySource: mode });
  });
});
