import { describe, expect, it } from 'vitest';
import { type Speaker, buildSpeakerNameMap } from '../hooks/useSpeakers.js';
import {
  UNKNOWN_SPEAKER_LABEL,
  isProvisionalRowSpeaker,
  isUnknownSpeakerLabel,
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

  it('labels a low-evidence voice honestly without promising background work', () => {
    const provisional = speaker({ id: 'startup', match_source: 'provisional' });
    expect(speakerChipLabel(provisional, ['startup'])).toBe('Unknown speaker');
  });

  it('labels an unassigned row as unknown instead of showing a permanent progress state', () => {
    expect(speakerCaptionName(null, new Map(), [])).toBe('Unknown speaker');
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
    it('keeps an unpromoted transcript identity unnumbered', () => {
      const speakers = [
        speaker({ id: 'sp-1', created_at: 100 }),
        speaker({ id: 'sp-2', created_at: 200 }),
      ];
      const order = speakerNumberingOrder(speakers);
      expect(order).toEqual(['sp-1', 'sp-2']);
      expect(speakerCaptionName('sp-3', new Map(), order)).toBe('Unknown speaker');
    });

    it('keeps existing list indices fixed and ignores nullish / duplicate ids', () => {
      const speakers = [
        speaker({ id: 'sp-b', created_at: 200 }),
        speaker({ id: 'sp-a', created_at: 100 }),
      ];
      const order = speakerNumberingOrder(speakers);
      expect(order).toEqual(['sp-a', 'sp-b']);
    });

    it('does not manufacture numbered speakers before the first list snapshot', () => {
      const order = speakerNumberingOrder([]);
      expect(order).toEqual([]);
      expect(speakerCaptionName('sp-y', new Map(), order)).toBe('Unknown speaker');
    });

    it('does not reserve a speaker number for a provisional partial hypothesis', () => {
      // A startup cluster can be visible only as "Identifying…" and then be
      // discarded. It must never occupy the session-sticky Speaker 1 slot,
      // otherwise the first confirmed real person starts as Speaker 2.
      const order = speakerNumberingOrder([speaker({ id: 'real-speaker', created_at: 100 })]);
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

describe('isUnknownSpeakerLabel (LUM-0134 coalescing guard)', () => {
  it('matches exactly what the caption/chip resolvers emit for a provisional speaker', () => {
    // `LiveTranscriptPartialLayer` coalesces trailing provisional turns by
    // testing the RESOLVED NAME against this label. If the two ever drift, the
    // trailing turns stop merging and the live tail duplicates rows.
    expect(isUnknownSpeakerLabel(speakerCaptionName(null, new Map(), []))).toBe(true);
    expect(isUnknownSpeakerLabel(speakerCaptionName('sp-x', new Map(), []))).toBe(true);
    expect(
      isUnknownSpeakerLabel(speakerChipLabel(speaker({ match_source: 'provisional' }), []))
    ).toBe(true);
  });

  it('is false for anything that does distinguish a speaker', () => {
    expect(isUnknownSpeakerLabel(speakerCaptionName('sp-1', new Map(), ['sp-1']))).toBe(false);
    expect(
      isUnknownSpeakerLabel(speakerCaptionName('sp-1', new Map([['sp-1', 'Rashid']]), []))
    ).toBe(false);
    expect(isUnknownSpeakerLabel(UNKNOWN_SPEAKER_LABEL.toLowerCase())).toBe(false);
  });
});

describe('isProvisionalRowSpeaker — the one fold rule (LUM-0191)', () => {
  // Two surfaces folded the same transcript with two predicates: a label test
  // in the live layer and an id test (`speakerId == null ||
  // provisionalSpeakerIds.has(id)`) in the session pane. These are the two
  // rows where the answers differ, which is why there is now one rule.
  const resolve = (speakerMap: Map<string, string>, order: string[]) => (id: string | null) =>
    speakerCaptionName(id, speakerMap, order);

  it('folds an acoustic hypothesis the speaker projection has never heard of', () => {
    // Not null, and not in the provisional id set either — the id test said
    // "identified" while the row on screen read `Unknown speaker`.
    expect(isProvisionalRowSpeaker('acoustic-only', resolve(new Map(), ['sp-1']))).toBe(true);
  });

  it('a provisional cluster cannot carry a name, which is what keeps the two folds equal', () => {
    // Both surfaces fold with this rule but invalidate on different signals:
    // the session pane on `speakerMap` (which contains provisional clusters),
    // the live layer on a revision built from the promoted speakers only. They
    // agree only because `buildSpeakerNameMap` resolves every provisional
    // cluster to the sentinel BEFORE it reads the name, so no provisional-only
    // change can flip the predicate. If this test ever fails, the fix is not
    // here — it is that the two folds must invalidate on the same signal, or
    // the row counts will index a longer list than the one on screen.
    const map = buildSpeakerNameMap([
      speaker({ id: 'sp-prov', name: 'Ada Lovelace', match_source: 'provisional' }),
    ]);
    expect(map.get('sp-prov')).toBe(UNKNOWN_SPEAKER_LABEL);
    expect(isProvisionalRowSpeaker('sp-prov', resolve(map, []))).toBe(true);
  });

  it('folds an unattributed row and keeps a numbered one', () => {
    expect(isProvisionalRowSpeaker(null, resolve(new Map(), ['sp-1']))).toBe(true);
    expect(isProvisionalRowSpeaker('sp-1', resolve(new Map(), ['sp-1']))).toBe(false);
  });
});
