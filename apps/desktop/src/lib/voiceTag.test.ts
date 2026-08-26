import { describe, expect, it } from 'vitest';
import { speakerCaptionName } from './speakerDisplay.js';
import {
  mergeVoiceTagOrder,
  voiceTagAccessibleLabel,
  voiceTagForSpeaker,
  voiceTagLabel,
} from './voiceTag.js';

describe('voiceTagLabel', () => {
  it('numbers slots as letters, not digits', () => {
    // "Speaker N" numbering is reserved for backend-promoted speakers
    // (LUM-0128/0129); a digit here would read as that identity.
    expect(voiceTagLabel(0)).toBe('A');
    expect(voiceTagLabel(1)).toBe('B');
    expect(voiceTagLabel(25)).toBe('Z');
    expect(voiceTagLabel(0)).not.toMatch(/\d/);
  });

  it('never runs out of tags', () => {
    expect(voiceTagLabel(26)).toBe('AA');
    expect(voiceTagLabel(27)).toBe('AB');
    expect(voiceTagLabel(51)).toBe('AZ');
    expect(voiceTagLabel(52)).toBe('BA');
  });

  it('clamps nonsense input instead of throwing on a render path', () => {
    expect(voiceTagLabel(-1)).toBe('A');
    expect(voiceTagLabel(Number.NaN)).toBe('A');
  });

  it('is injective across the first 200 slots', () => {
    const seen = new Set<string>();
    for (let i = 0; i < 200; i += 1) seen.add(voiceTagLabel(i));
    expect(seen.size).toBe(200);
  });
});

describe('mergeVoiceTagOrder', () => {
  it('appends newly-seen ids', () => {
    expect(mergeVoiceTagOrder([], ['a', 'b'])).toEqual(['a', 'b']);
    expect(mergeVoiceTagOrder(['a', 'b'], ['a', 'b', 'c'])).toEqual(['a', 'b', 'c']);
  });

  it('never reorders or drops — a tag that moves is worse than no tag', () => {
    // `stickyNumberingOrder` compacts away merged ids; voice tags must not,
    // or a later speaker inherits a letter the user already learned.
    expect(mergeVoiceTagOrder(['a', 'b', 'c'], ['c', 'a'])).toEqual(['a', 'b', 'c']);
    expect(mergeVoiceTagOrder(['a', 'b'], ['b', 'a', 'z'])).toEqual(['a', 'b', 'z']);
  });

  it('returns the same array reference when nothing is new', () => {
    const previous = ['a', 'b'];
    expect(mergeVoiceTagOrder(previous, ['b', 'a'])).toBe(previous);
  });

  it('ignores empty ids', () => {
    expect(mergeVoiceTagOrder([], ['a', '', 'b'])).toEqual(['a', 'b']);
  });

  it('admits only ids present in the authoritative speaker projection', () => {
    const eligible = new Set(['a', 'c']);
    expect(mergeVoiceTagOrder([], ['a', 'b', 'c'], eligible, 20)).toEqual(['a', 'c']);
  });

  it('never spends more stable identities than the configured speaker budget', () => {
    const previous = ['a', 'b'];
    expect(mergeVoiceTagOrder(previous, ['a', 'b', 'c'], new Set(['a', 'b', 'c']), 2)).toBe(
      previous
    );
  });
});

describe('voiceTagForSpeaker', () => {
  it('gives two different diarization ids two different tags', () => {
    const order = ['spk-1', 'spk-2'];
    expect(voiceTagForSpeaker('spk-1', order)).toBe('A');
    expect(voiceTagForSpeaker('spk-2', order)).toBe('B');
  });

  it('is null when there is no speaker id at all', () => {
    expect(voiceTagForSpeaker(null, ['a'])).toBeNull();
    expect(voiceTagForSpeaker(undefined, ['a'])).toBeNull();
    expect(voiceTagForSpeaker('', ['a'])).toBeNull();
  });

  it('gives an unseen id the slot its first final will claim (no flicker)', () => {
    // Only the in-flight partial tail can hold an id that has not landed in
    // finals yet, so "next free slot" is the tag it keeps once it does.
    expect(voiceTagForSpeaker('spk-3', ['spk-1', 'spk-2'])).toBe('C');
    expect(voiceTagForSpeaker('spk-3', ['spk-1', 'spk-2', 'spk-3'])).toBe('C');
  });

  it('separates speakers the display name cannot — the LUM-0134 defect', () => {
    // Both rows resolve to the identical literal label, which is exactly why a
    // name-derived marker (initials) collapses to one value for all of them.
    const speakerMap = new Map<string, string>();
    const numberingOrder: string[] = []; // neither speaker promoted yet
    const nameA = speakerCaptionName('spk-1', speakerMap, numberingOrder);
    const nameB = speakerCaptionName('spk-2', speakerMap, numberingOrder);
    expect(nameA).toBe(nameB);

    const tagOrder = ['spk-1', 'spk-2'];
    expect(voiceTagForSpeaker('spk-1', tagOrder)).not.toBe(voiceTagForSpeaker('spk-2', tagOrder));
  });
});

describe('voiceTagAccessibleLabel', () => {
  it('names the marker for screen readers without claiming an identity', () => {
    expect(voiceTagAccessibleLabel('B')).toBe('Voice B');
    expect(voiceTagAccessibleLabel('B')).not.toMatch(/speaker/i);
  });

  it('does not present a rejected acoustic hypothesis as a distinct person', () => {
    expect(voiceTagAccessibleLabel('?')).toBe('Unresolved voice');
  });
});
