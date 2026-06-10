import { describe, expect, it } from 'vitest';
import type { Speaker } from '../hooks/useSpeakers.js';
import { speakerLabelsFingerprint, stableSpeakerChromeForOrder } from './stableSpeakerChrome.js';

function speaker(overrides: Partial<Speaker> = {}): Speaker {
  return {
    id: 'sp-1',
    meeting_id: 'm-1',
    label: 'S1',
    name: null,
    match_source: 'unknown',
    ...overrides,
  };
}

describe('stableSpeakerChromeForOrder', () => {
  it('resolves assigned names and stable Speaker N labels', () => {
    const order = ['sp-1', 'sp-2'];
    const map = new Map([['sp-1', 'Alice']]);
    const status = new Map<string, 'auto' | 'manual' | 'unknown'>();
    const chrome = stableSpeakerChromeForOrder(order, map, status);
    expect(chrome.speakerName('sp-1')).toBe('Alice');
    expect(chrome.speakerName('sp-2')).toBe('Speaker 2');
  });
});

describe('speakerLabelsFingerprint', () => {
  it('changes when an assigned name changes', () => {
    const before = speakerLabelsFingerprint([speaker()]);
    const after = speakerLabelsFingerprint([speaker({ name: 'Alice' })]);
    expect(before).not.toBe(after);
  });
});
