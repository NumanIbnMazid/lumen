import { describe, expect, it } from 'vitest';
import type { Speaker } from '../hooks/useSpeakers.js';
import {
  speakerCaptionName,
  speakerChipLabel,
  speakerDisplayName,
  speakerIsUnidentified,
  speakerMatchStatus,
  speakerNumberingOrder,
  stableSpeakerOrder,
  stickyNumberingOrder,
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

  it('keeps a low-evidence startup voice in an identifying state', () => {
    const provisional = speaker({ id: 'startup', match_source: 'provisional' });
    expect(speakerChipLabel(provisional, ['startup'])).toBe('Identifying…');
  });

  it('labels an unassigned live row as identifying instead of a numbered speaker', () => {
    expect(speakerCaptionName(null, new Map(), [])).toBe('Identifying…');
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

  describe('speakerNumberingOrder', () => {
    it('numbers a transcript speaker missing from the list (strip not caught up yet)', () => {
      const speakers = [
        speaker({ id: 'sp-1', created_at: 100 }),
        speaker({ id: 'sp-2', created_at: 200 }),
      ];
      // The brand-new speaker `sp-3` is already in the transcript but the
      // speaker-strip refresh has not landed, so it is absent from `speakers`.
      const order = speakerNumberingOrder(speakers, ['sp-1', 'sp-2', 'sp-3']);
      expect(order).toEqual(['sp-1', 'sp-2', 'sp-3']);
      // Previously this rendered as a bare "Speaker"; now it gets a number.
      expect(speakerCaptionName('sp-3', new Map(), order)).toBe('Speaker 3');
    });

    it('keeps existing list indices fixed and ignores nullish / duplicate ids', () => {
      const speakers = [
        speaker({ id: 'sp-b', created_at: 200 }),
        speaker({ id: 'sp-a', created_at: 100 }),
      ];
      const order = speakerNumberingOrder(speakers, [null, 'sp-a', undefined, 'sp-a', 'sp-c']);
      // List order is first-seen (created_at): sp-a, sp-b; sp-c appended once.
      expect(order).toEqual(['sp-a', 'sp-b', 'sp-c']);
    });

    it('falls back to transcript-only order when the list is empty', () => {
      const order = speakerNumberingOrder([], ['sp-x', 'sp-y']);
      expect(order).toEqual(['sp-x', 'sp-y']);
      expect(speakerCaptionName('sp-y', new Map(), order)).toBe('Speaker 2');
    });

    it('does not reserve a speaker number for a provisional partial hypothesis', () => {
      // A startup cluster can be visible only as "Identifying…" and then be
      // discarded. It must never occupy the session-sticky Speaker 1 slot,
      // otherwise the first confirmed real person starts as Speaker 2.
      const order = speakerNumberingOrder(
        [],
        ['startup-hypothesis', 'real-speaker'],
        new Set(['startup-hypothesis'])
      );
      expect(order).toEqual(['real-speaker']);
      expect(speakerCaptionName('real-speaker', new Map(), order)).toBe('Speaker 1');
    });
  });
});

describe('stickyNumberingOrder (LUM-0055 label-churn fix)', () => {
  it('compacts merged-away hypothesis holes while preserving surviving speaker order', () => {
    const previous = ['speaker-a', 'discarded-b', 'discarded-c', 'speaker-d'];
    const incoming = ['speaker-a', 'speaker-d'];

    expect(stickyNumberingOrder(previous, incoming)).toEqual(['speaker-a', 'speaker-d']);
  });

  it('compacts numbering when an earlier id disappears after a merge', () => {
    const first = stickyNumberingOrder([], ['sp-a', 'sp-b', 'sp-c']);
    expect(speakerCaptionName('sp-c', new Map(), first)).toBe('Speaker 3');
    // sp-a merges away — the visible strip and transcript both compact.
    const second = stickyNumberingOrder(first, ['sp-b', 'sp-c']);
    expect(speakerCaptionName('sp-b', new Map(), second)).toBe('Speaker 1');
    expect(speakerCaptionName('sp-c', new Map(), second)).toBe('Speaker 2');
  });

  it('never reorders on created_at churn, appends genuinely new ids', () => {
    const first = stickyNumberingOrder([], ['sp-a', 'sp-b']);
    // Backend reshuffle (fork replaced sp-a's cluster ordering) + newcomer.
    const second = stickyNumberingOrder(first, ['sp-b', 'sp-a', 'sp-new']);
    expect(second).toEqual(['sp-a', 'sp-b', 'sp-new']);
    expect(speakerCaptionName('sp-new', new Map(), second)).toBe('Speaker 3');
  });

  it('passes incoming through on first call and ignores empty ids', () => {
    expect(stickyNumberingOrder([], ['sp-1'])).toEqual(['sp-1']);
    expect(stickyNumberingOrder(['sp-1'], ['', 'sp-1', 'sp-2'])).toEqual(['sp-1', 'sp-2']);
  });
});
