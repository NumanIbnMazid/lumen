import { describe, expect, it } from 'vitest';
import type { Speaker } from '../hooks/useSpeakers.js';
import {
  speakerCaptionName,
  speakerChipLabel,
  speakerDisplayName,
  speakerIsUnidentified,
  speakerMatchStatus,
  stableSpeakerOrder,
} from './speakerDisplay.js';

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

describe('speakerDisplay', () => {
  it('prefers assigned name over diarization label', () => {
    expect(speakerDisplayName(speaker({ name: 'Alice' }))).toBe('Alice');
  });

  it('falls back to diarization label when unnamed', () => {
    expect(speakerDisplayName(speaker())).toBe('S1');
  });

  it('treats voice_library match as auto', () => {
    expect(speakerMatchStatus(speaker({ match_source: 'voice_library' }))).toBe('auto');
  });

  it('flags unnamed speakers as unidentified', () => {
    expect(speakerIsUnidentified(speaker())).toBe(true);
    expect(speakerIsUnidentified(speaker({ name: 'Bob' }))).toBe(false);
  });

  it('uses Speaker N for unnamed chips', () => {
    const sp = speaker({ id: 'sp-2' });
    expect(speakerChipLabel(sp, ['sp-1', 'sp-2'])).toBe('Speaker 2');
    expect(speakerChipLabel(speaker({ name: 'Alice' }), ['sp-1'])).toBe('Alice');
  });

  it('speakerCaptionName matches chip numbering for unnamed speakers', () => {
    const map = new Map<string, string>();
    expect(speakerCaptionName('sp-2', map, ['sp-1', 'sp-2'])).toBe('Speaker 2');
    map.set('sp-1', 'Alice');
    expect(speakerCaptionName('sp-1', map, ['sp-1', 'sp-2'])).toBe('Alice');
  });

  it('speakerChipLabel maps diarization labels to stable Speaker N (not S1/S2)', () => {
    const order = stableSpeakerOrder([
      speaker({ id: 'sp-s1', label: 'S1', created_at: 100 }),
      speaker({ id: 'sp-s2', label: 'S2', created_at: 400 }),
      speaker({ id: 'sp-s3', label: 'S3', created_at: 200 }),
    ]);
    expect(speakerChipLabel(speaker({ id: 'sp-s1', label: 'S1' }), order)).toBe('Speaker 1');
    expect(speakerChipLabel(speaker({ id: 'sp-s2', label: 'S2' }), order)).toBe('Speaker 3');
    expect(speakerChipLabel(speaker({ id: 'sp-s3', label: 'S3' }), order)).toBe('Speaker 2');
  });

  it('stableSpeakerOrder keeps Speaker N fixed when label-sorted order shifts', () => {
    const third = speaker({ id: 'sp-s3', label: 'S3', created_at: 300 });
    const later = [
      speaker({ id: 'sp-l1', label: 'L1', created_at: 400 }),
      speaker({ id: 'sp-l2', label: 'L2', created_at: 500 }),
      speaker({ id: 'sp-l3', label: 'L3', created_at: 600 }),
      speaker({ id: 'sp-l4', label: 'L4', created_at: 700 }),
      speaker({ id: 'sp-l5', label: 'L5', created_at: 800 }),
      speaker({ id: 'sp-s1', label: 'S1', created_at: 100 }),
      speaker({ id: 'sp-s2', label: 'S2', created_at: 200 }),
      third,
    ];
    const labelSortedOrder = [...later]
      .sort((a, b) => a.label.localeCompare(b.label))
      .map((s) => s.id);
    expect(speakerChipLabel(third, labelSortedOrder)).toBe('Speaker 8');

    const stable = stableSpeakerOrder(later);
    expect(speakerChipLabel(third, stable)).toBe('Speaker 3');
    expect(speakerCaptionName('sp-s3', new Map(), stable)).toBe('Speaker 3');
  });
});
