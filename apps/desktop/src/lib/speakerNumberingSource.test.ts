import { beforeEach, describe, expect, it } from 'vitest';
import {
  publishSpeakerNumberingOrder,
  publishedSpeakerNumberingOrder,
  resetSpeakerNumberingSourceForTests,
} from './speakerNumberingSource.js';

describe('the published numbering order of a meeting (LUM-0329)', () => {
  beforeEach(() => resetSpeakerNumberingSourceForTests());

  it('is nothing until something reads the meeting, and nothing for no meeting', () => {
    expect(publishedSpeakerNumberingOrder('m1')).toBeUndefined();
    expect(publishedSpeakerNumberingOrder(null)).toBeUndefined();
    expect(publishedSpeakerNumberingOrder(undefined)).toBeUndefined();
    expect(publishedSpeakerNumberingOrder('')).toBeUndefined();
  });

  it('keeps the same array for an unchanged order, so a memo keyed on it holds', () => {
    const first = ['a', 'b'];
    publishSpeakerNumberingOrder('m1', first);
    publishSpeakerNumberingOrder('m1', ['a', 'b']);
    expect(publishedSpeakerNumberingOrder('m1')).toBe(first);

    const changed = ['a', 'b', 'c'];
    publishSpeakerNumberingOrder('m1', changed);
    expect(publishedSpeakerNumberingOrder('m1')).toBe(changed);
    // The same ids in another order are another order.
    publishSpeakerNumberingOrder('m1', ['b', 'a', 'c']);
    expect(publishedSpeakerNumberingOrder('m1')).toEqual(['b', 'a', 'c']);
  });

  it('keeps meetings apart, and an empty list is an order too', () => {
    publishSpeakerNumberingOrder('m1', ['a']);
    publishSpeakerNumberingOrder('m2', []);
    expect(publishedSpeakerNumberingOrder('m1')).toEqual(['a']);
    expect(publishedSpeakerNumberingOrder('m2')).toEqual([]);
  });

  it('remembers a few meetings and lets go of the one written longest ago', () => {
    for (const meeting of ['m1', 'm2', 'm3', 'm4']) publishSpeakerNumberingOrder(meeting, ['x']);
    // Writing m1 again makes m2 the oldest.
    publishSpeakerNumberingOrder('m1', ['x', 'y']);
    publishSpeakerNumberingOrder('m5', ['x']);
    expect(publishedSpeakerNumberingOrder('m2')).toBeUndefined();
    for (const meeting of ['m1', 'm3', 'm4', 'm5']) {
      expect(publishedSpeakerNumberingOrder(meeting)).toBeDefined();
    }
  });
});
