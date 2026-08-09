import { describe, expect, it } from 'vitest';
import { type Speaker, buildSpeakerNameMap } from '../hooks/useSpeakers.js';
import {
  type SpeakerIdentityGap,
  UNKNOWN_SPEAKER_LABEL,
  assignedSpeakerName,
  isProvisionalRowSpeaker,
  isUnknownSpeakerLabel,
  noIdentityLabelSet,
  speakerCaptionName,
  speakerChipLabel,
  speakerDisplayName,
  speakerIdentityGap,
  speakerIdentityGapLabel,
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

  it('does not expose a raw diarization label when unnamed', () => {
    expect(speakerDisplayName(speaker())).toBe(speakerIdentityGapLabel('unnumbered'));
  });

  it('treats voice_library match as auto', () => {
    expect(speakerMatchStatus(speaker({ match_source: 'voice_library' }))).toBe('auto');
  });

  it('flags unnamed speakers as unidentified', () => {
    expect(speakerIsUnidentified(speaker())).toBe(true);
    expect(speakerIsUnidentified(speaker({ name: 'Bob' }))).toBe(false);
  });

  it('treats case/whitespace raw-label echoes as unidentified everywhere', () => {
    const echoed = speaker({
      id: 'durable-anonymous',
      label: 'provider-speaker-7',
      name: ' Provider-Speaker-7 ',
      match_source: 'local_acoustic',
    });

    expect(assignedSpeakerName(echoed)).toBeNull();
    expect(speakerIsUnidentified(echoed)).toBe(true);
    expect(speakerDisplayName(echoed)).toBe(speakerIdentityGapLabel('unnumbered'));
    expect(speakerChipLabel(echoed, ['durable-anonymous'])).toBe('Speaker 1');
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

  it('never exposes a raw provider or local label while numbering is not ready', () => {
    const unnumbered = speaker({ id: 'opaque-id', label: 'provider-speaker-7' });

    expect(speakerChipLabel(unnumbered, [])).toBe(speakerIdentityGapLabel('unnumbered'));
    expect(speakerChipLabel(unnumbered, [])).not.toContain('provider-speaker-7');
  });

  it('shows the known identity from the production voice_library shape', () => {
    const returning = speaker({
      name: 'Rashid',
      voice_profile_id: 'profile-known',
      match_source: 'voice_library',
    });

    expect(speakerChipLabel(returning, [])).toBe('Rashid');
  });

  it('does not trust identity fields on a provisional row', () => {
    const impossible = speaker({
      name: 'Rashid',
      voice_profile_id: 'profile-known',
      match_source: 'provisional',
    });

    expect(speakerChipLabel(impossible, [])).toBe(speakerIdentityGapLabel('unpromoted'));
  });

  // The next two tests pin the owner's copy decision in `e3897fce`
  // (2026-07-25), which replaced `Identifying…` with `Unknown speaker` at
  // exactly the three sites the identity-gap table now covers. The reason is in
  // the test names: for a cluster the promotion gate never clears, a
  // progress-flavoured label promises work that never arrives.
  //
  // They assert the literal words on purpose. Route them through
  // `speakerIdentityGapLabel` and a copy change stops being visible here, which
  // is precisely what must not happen: changing what a reader reads has to be a
  // deliberate edit to these two lines, not a silent consequence of editing the
  // table.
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
      // A startup cluster can be visible only as an unnamed row and then be
      // discarded. It must never occupy the session-sticky Speaker 1 slot,
      // otherwise the first confirmed real person starts as Speaker 2.
      //
      // This comment said "visible only as \"Identifying…\"" until 2026-08-08.
      // False since `e3897fce`: no code path in the app emits that string —
      // `grep -rn Identifying apps/desktop/src apps/desktop/src-tauri/src`
      // matches comments only, measured twice in this tree.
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

  it('an unnamed provisional cluster remains unresolved', () => {
    // The assertion names the `unpromoted` gap rather than `UNKNOWN_SPEAKER_LABEL`
    // so that a deliberate copy change to one entry leaves this invariant green.
    // Read as equality with the unattributed constant it went red under exactly
    // that mutation, which would have pointed the next reader at the fold when
    // nothing about the fold had changed.
    const map = buildSpeakerNameMap([speaker({ id: 'sp-prov', match_source: 'provisional' })]);
    expect(map.get('sp-prov')).toBe(speakerIdentityGapLabel('unpromoted'));
    expect(isProvisionalRowSpeaker('sp-prov', resolve(map, []))).toBe(true);
  });

  it('a production-reachable known-profile repair changes only keyed-row chrome', () => {
    const keyedRow = Object.freeze({
      turnKey: 'turn-0123456789abcdef0123456789abcdef',
      speakerId: 'sp-known',
    });
    const unresolvedMap = buildSpeakerNameMap([
      speaker({ id: keyedRow.speakerId, match_source: 'provisional' }),
    ]);
    const knownMap = buildSpeakerNameMap([
      speaker({
        id: keyedRow.speakerId,
        name: 'Rashid',
        voice_profile_id: 'profile-known',
        match_source: 'voice_library',
      }),
    ]);

    expect(speakerCaptionName(keyedRow.speakerId, unresolvedMap, [])).toBe(
      speakerIdentityGapLabel('unpromoted')
    );
    expect(speakerCaptionName(keyedRow.speakerId, knownMap, [])).toBe('Rashid');
    expect(keyedRow.turnKey).toBe('turn-0123456789abcdef0123456789abcdef');
  });

  it('folds an unattributed row and keeps a numbered one', () => {
    expect(isProvisionalRowSpeaker(null, resolve(new Map(), ['sp-1']))).toBe(true);
    expect(isProvisionalRowSpeaker('sp-1', resolve(new Map(), ['sp-1']))).toBe(false);
  });
});

describe('SpeakerIdentityGap — one label was answering three questions', () => {
  const provisionalMap = buildSpeakerNameMap([
    speaker({ id: 'sp-prov', match_source: 'provisional' }),
  ]);

  /**
   * Every shape a row's speaker can take, with the gap it belongs to. This is
   * the whole classification: if a shape is missing here it is because
   * `speakerCaptionName` has no branch for it.
   */
  const shapes: {
    what: string;
    speakerId: string | null;
    speakerMap: Map<string, string>;
    order: string[];
    gap: SpeakerIdentityGap | null;
  }[] = [
    {
      what: 'the engine attributed these words to no voice at all',
      speakerId: null,
      speakerMap: new Map(),
      order: ['sp-1'],
      gap: 'unattributed',
    },
    {
      what: 'a cluster the promotion gate has not cleared',
      speakerId: 'sp-prov',
      speakerMap: provisionalMap,
      order: [],
      gap: 'unpromoted',
    },
    {
      what: 'a transcript-only acoustic hypothesis the projection has never sent',
      speakerId: 'acoustic-only',
      speakerMap: new Map(),
      order: ['sp-1'],
      gap: 'unnumbered',
    },
    {
      what: 'a promoted, unnamed speaker holding a reserved number',
      speakerId: 'sp-1',
      speakerMap: new Map(),
      order: ['sp-1'],
      gap: null,
    },
    {
      what: 'a speaker with an assigned name',
      speakerId: 'sp-1',
      speakerMap: new Map([['sp-1', 'Rashid']]),
      order: [],
      gap: null,
    },
  ];

  it.each(shapes)('classifies $what', ({ speakerId, speakerMap, order, gap }) => {
    expect(speakerIdentityGap(speakerId, speakerMap, order)).toBe(gap);
  });

  it.each(shapes)(
    'the gap and the rendered label cannot disagree for $what',
    ({ speakerId, speakerMap, order, gap }) => {
      // The reason `speakerIdentityGap` is a second function instead of a second
      // return value is that the caption resolver is on the per-row per-frame
      // path. The cost of that is two copies of the resolution order, and this
      // is what stops them drifting: LUM-0191 was two surfaces folding one
      // transcript with two predicates that disagreed on two rows.
      const label = speakerCaptionName(speakerId, speakerMap, order);
      expect(isUnknownSpeakerLabel(label)).toBe(gap !== null);
      if (gap) expect(label).toBe(speakerIdentityGapLabel(gap));
    }
  );

  it('folds all three gaps and only those three', () => {
    // `isProvisionalRowSpeaker` is the one fold rule, and it must not become
    // "folds `unattributed` but not `unpromoted`" the day the copy diverges.
    for (const { speakerId, speakerMap, order, gap } of shapes) {
      const resolved = (id: string | null) => speakerCaptionName(id, speakerMap, order);
      expect(isProvisionalRowSpeaker(speakerId, resolved)).toBe(gap !== null);
    }
  });

  it('derives the fold set from the label table instead of restating the strings', () => {
    // `isUnknownSpeakerLabel` used to be `name === UNKNOWN_SPEAKER_LABEL`, so a
    // gap given different words stopped matching the predicate the fold uses.
    // Whether that could actually move a row boundary is NOT measured: on the
    // three committed captures the mutation moves nothing, because
    // `meetingRowTruth` and `captionRowStability` build their own name maps and
    // the captures hold no unpromoted cluster row (2026-08-08, twice). This test
    // pins the structure, and the claim stops there.
    //
    // Proving it with a divergent table rather than the shipped one is the
    // point: a hand-written set passes against the shipped strings too, and only
    // stops passing on the change it is supposed to catch.
    const divergent = {
      unattributed: 'Unknown speaker',
      unpromoted: 'Still listening',
      unnumbered: 'Not numbered yet',
    } as const;
    const set = noIdentityLabelSet(divergent);
    expect([...set].sort()).toEqual(['Not numbered yet', 'Still listening', 'Unknown speaker']);
  });

  it('gives every gap a label, so a new gap cannot ship without a copy decision', () => {
    // The `Record` type is the exhaustiveness check — `tsc` fails if a member of
    // the union is missing — and the loop makes it a runtime one too.
    const everyGap: Record<SpeakerIdentityGap, true> = {
      unattributed: true,
      unpromoted: true,
      unnumbered: true,
    };
    for (const gap of Object.keys(everyGap) as SpeakerIdentityGap[]) {
      expect(speakerIdentityGapLabel(gap).trim().length).toBeGreaterThan(0);
    }
  });

  it('all three gaps still read the same words, which is why no row grouping moved', () => {
    // Measured in this tree, twice, on 2026-08-08: splitting the label three
    // ways changed no gate figure, because the split is structural and the words
    // are the owner's from `e3897fce`.
    //
    // If this test ever fails, the copy has diverged deliberately, and one gate
    // must be fixed in the SAME change or it will lie. Measured under exactly
    // that mutation: the soniox `.fails` acceptance test for the owner's second
    // complaint (`meetingCaptionQuality.test.ts:592`) selects rows by
    // `label === UNKNOWN_SPEAKER_LABEL`, so unpromoted rows leave its count, the
    // dwell drops from `worst=38 frames (9120ms) unknownRowFrames=46` to
    // `6 frames (1440ms)` and 7, and vitest reports `Expect test to fail`. The
    // acceptance gate greens on a copy edit with no behaviour change. Every
    // equality comparison against `UNKNOWN_SPEAKER_LABEL` outside this file has
    // to become `isUnknownSpeakerLabel` first.
    expect(speakerIdentityGapLabel('unpromoted')).toBe(UNKNOWN_SPEAKER_LABEL);
    expect(speakerIdentityGapLabel('unnumbered')).toBe(UNKNOWN_SPEAKER_LABEL);
  });
});
