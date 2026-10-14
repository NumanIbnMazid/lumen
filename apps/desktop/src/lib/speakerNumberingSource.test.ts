import { beforeEach, describe, expect, it } from 'vitest';
import {
  publishSpeakerNumberingOrder,
  publishedSpeakerNumberingOrder,
  resetSpeakerNumberingSourceForTests,
  retainSpeakerNumberingOrder,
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

  it('keeps an order while something reads the meeting and forgets it with the last reader', () => {
    const first = retainSpeakerNumberingOrder('m1');
    const second = retainSpeakerNumberingOrder('m1');
    const other = retainSpeakerNumberingOrder('m2');
    publishSpeakerNumberingOrder('m1', ['a', 'b']);
    publishSpeakerNumberingOrder('m2', ['x']);

    first();
    expect(publishedSpeakerNumberingOrder('m1')).toEqual(['a', 'b']);
    // Counting the same reader out twice counts once.
    first();
    expect(publishedSpeakerNumberingOrder('m1')).toEqual(['a', 'b']);
    second();
    expect(publishedSpeakerNumberingOrder('m1')).toBeUndefined();
    expect(publishedSpeakerNumberingOrder('m2')).toEqual(['x']);
    other();
    expect(publishedSpeakerNumberingOrder('m2')).toBeUndefined();
  });

  it('keeps every meeting that has a reader, however many there are', () => {
    // The sessions list mounts one reader for each row.
    const meetings = Array.from({ length: 12 }, (_, index) => `m${index}`);
    for (const meeting of meetings) {
      retainSpeakerNumberingOrder(meeting);
      publishSpeakerNumberingOrder(meeting, [meeting]);
    }
    for (const meeting of meetings) {
      expect(publishedSpeakerNumberingOrder(meeting)).toEqual([meeting]);
    }
  });
});
