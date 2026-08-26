import { describe, expect, it } from 'vitest';
import {
  type Sentence,
  markSpeakerContinuations,
  speakerContinuationStateAfter,
  stepSpeakerContinuation,
} from './transcript.js';

/**
 * LUM-0207. One person talking continuously rendered as several rows, each
 * stamped with their name and avatar, so it read as several turns:
 *
 *   00:00  KP  Known person: [opening phrase]
 *   00:16  KP  Known person: [same monologue continues]
 *   00:41  KP  Known person: [same monologue continues]
 *
 * The break itself is wanted — an unbounded row is the wall of text LUM-0203
 * was about. What is not wanted is the repeated identity.
 */

const row = (
  id: string,
  speakerId: string | null,
  timing: { startMs?: number; endMs?: number } = {}
): Sentence => ({
  id,
  speakerId,
  startMs: timing.startMs ?? 0,
  endMs: timing.endMs ?? 1_000,
  text: `words ${id}`,
  speakerUpdatedAt: null,
  speakerUpdateReason: null,
  isComplete: true,
});

describe('marking rows that continue the same speaker', () => {
  it("marks every row after the first in one speaker's run", () => {
    const marked = markSpeakerContinuations([
      row('a', 'spk-a'),
      row('b', 'spk-a'),
      row('c', 'spk-a'),
    ]);
    expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, true, true]);
  });

  it('never marks the row where the speaker changes', () => {
    const marked = markSpeakerContinuations([
      row('a', 'spk-a'),
      row('b', 'spk-a'),
      row('c', 'spk-b'),
      row('d', 'spk-b'),
      row('e', 'spk-a'),
    ]);
    expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, true, false, true, false]);
  });

  it('marks different cluster ids linked to one saved profile as one visual paragraph', () => {
    const identities = new Map([
      ['cluster-a', 'profile:known-person'],
      ['cluster-b', 'profile:known-person'],
    ]);
    const marked = markSpeakerContinuations(
      [row('a', 'cluster-a'), row('b', 'cluster-b')],
      identities
    );

    expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, true]);
  });

  it('does not merge two people merely because their displayed names match', () => {
    const identities = new Map([
      ['cluster-a', 'profile:person-a'],
      ['cluster-b', 'profile:person-b'],
    ]);
    const marked = markSpeakerContinuations(
      [row('a', 'cluster-a'), row('b', 'cluster-b')],
      identities
    );

    expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, false]);
  });

  it('an honestly unknown interruption ends the paragraph in both directions', () => {
    const identities = new Map([
      ['cluster-a', 'profile:known-person'],
      ['cluster-b', 'profile:known-person'],
    ]);
    const marked = markSpeakerContinuations(
      [row('a', 'cluster-a'), row('unknown', null), row('b', 'cluster-b')],
      identities
    );

    expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, false, false]);
  });

  it('the same cluster resuming after a short, adjacent unattributed row is not re-headed', () => {
    // LUM-0230 finding 1 / LUM-0192: a continuous run of speech interrupted by
    // one row the engine never attributed at all — not a different named
    // speaker, not a profile-linked different cluster, the identical live
    // cluster on both sides, well inside the backend's own envelope for this
    // inference (a 200ms row, 200ms either side). The gap asserts nothing
    // about who spoke during it (row 'unknown' stays unheaded, per the
    // invariant below); the return of the exact same cluster asserts nothing
    // NEW, so it no longer reopens a header.
    const marked = markSpeakerContinuations([
      row('a', 'cluster-a', { startMs: 0, endMs: 2_000 }),
      row('unknown', null, { startMs: 2_200, endMs: 2_400 }),
      row('c', 'cluster-a', { startMs: 2_600, endMs: 4_000 }),
    ]);
    expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, false, true]);
  });

  it('walks back past more than one adjacent unattributed row to the same cluster', () => {
    const marked = markSpeakerContinuations([
      row('a', 'cluster-a', { startMs: 0, endMs: 2_000 }),
      row('unknown-1', null, { startMs: 2_100, endMs: 2_400 }),
      row('unknown-2', null, { startMs: 2_450, endMs: 2_700 }),
      row('c', 'cluster-a', { startMs: 2_800, endMs: 4_000 }),
    ]);
    expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, false, false, true]);
  });

  it('a genuinely different cluster after the gap still reopens the header', () => {
    // Same shape as the resumption case above, but the row after the gap is a
    // voice that was never on screen before the interruption — nothing to
    // resume, so this stays a new turn.
    const marked = markSpeakerContinuations([
      row('a', 'cluster-a', { startMs: 0, endMs: 2_000 }),
      row('unknown', null, { startMs: 2_200, endMs: 2_400 }),
      row('c', 'cluster-b', { startMs: 2_600, endMs: 4_000 }),
    ]);
    expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, false, false]);
  });

  describe('bounded by the backend envelope for this identical inference (LUM-0192)', () => {
    it('refuses to bridge the exact traced shape: a contradicted interjection past both bounds', () => {
      // The flagship 96.27-98.96s elevenlabs interjection LUM-0230 findings 3
      // and 8 are about (deltas taken from the raw capture rows, not invented):
      // a 1,179ms leading gap AND a 2,140ms run, either one already past the
      // backend's own bound, and the returning row is majority a DIFFERENT AMI
      // truth speaker than its neighbours — the identical raw cluster id here
      // is the diarization error, not evidence of continuity.
      const marked = markSpeakerContinuations([
        row('before', 'c7cd80fd', { startMs: 93_839, endMs: 95_080 }),
        row('interjection', null, { startMs: 96_259, endMs: 98_399 }),
        row('after', 'c7cd80fd', { startMs: 98_399, endMs: 100_079 }),
      ]);
      expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, false, false]);
    });

    it('refuses when the unattributed run alone exceeds 1,200ms, even with tight adjacency', () => {
      const marked = markSpeakerContinuations([
        row('a', 'cluster-a', { startMs: 0, endMs: 2_000 }),
        row('unknown', null, { startMs: 2_100, endMs: 3_350 }), // 1,250ms run
        row('c', 'cluster-a', { startMs: 3_450, endMs: 5_000 }),
      ]);
      expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, false, false]);
    });

    it('refuses when the leading gap to the run alone exceeds 750ms, even with a short run', () => {
      const marked = markSpeakerContinuations([
        row('a', 'cluster-a', { startMs: 0, endMs: 2_000 }),
        row('unknown', null, { startMs: 2_800, endMs: 2_950 }), // 800ms leading gap
        row('c', 'cluster-a', { startMs: 3_050, endMs: 5_000 }),
      ]);
      expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, false, false]);
    });

    it('refuses when the trailing gap from the run alone exceeds 750ms, even with a short run', () => {
      const marked = markSpeakerContinuations([
        row('a', 'cluster-a', { startMs: 0, endMs: 2_000 }),
        row('unknown', null, { startMs: 2_200, endMs: 2_350 }),
        row('c', 'cluster-a', { startMs: 3_200, endMs: 5_000 }), // 850ms trailing gap
      ]);
      expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, false, false]);
    });

    it('refuses when several short unattributed rows together exceed the run bound', () => {
      // Each row is individually brief and each internal gap is tight, but the
      // whole run — first row's start to last row's end — is what the backend
      // bounds, not any single member.
      const marked = markSpeakerContinuations([
        row('a', 'cluster-a', { startMs: 0, endMs: 2_000 }),
        row('u1', null, { startMs: 2_100, endMs: 2_800 }),
        row('u2', null, { startMs: 2_850, endMs: 3_500 }), // run so far: 2,100-3,500 = 1,400ms
        row('c', 'cluster-a', { startMs: 3_600, endMs: 5_000 }),
      ]);
      expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, false, false, false]);
    });

    it('still bridges right at the boundary of both bounds', () => {
      const marked = markSpeakerContinuations([
        row('a', 'cluster-a', { startMs: 0, endMs: 2_000 }),
        row('unknown', null, { startMs: 2_750, endMs: 3_950 }), // 750ms leading gap, 1,200ms run
        row('c', 'cluster-a', { startMs: 4_700, endMs: 6_000 }), // 750ms trailing gap
      ]);
      expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, false, true]);
    });
  });

  describe('a real pause between two rows of the same cluster reopens the header (MAX_DIRECT_CONTINUATION_GAP_MS)', () => {
    it('a 10 s silent gap starts a fresh turn, even with no unattributed row between them', () => {
      // The soniox shape independent review named (LUM-0192 "the zero-headers
      // blind spot"): no unattributed row at all, the identical raw cluster on
      // both sides, and a real silence long enough that a reader would
      // perceive a new turn starting. Before this bound, the direct-adjacency
      // path had no time check at all and bridged regardless.
      const marked = markSpeakerContinuations([
        row('a', 'cluster-a', { startMs: 0, endMs: 2_000 }),
        row('b', 'cluster-a', { startMs: 12_000, endMs: 14_000 }),
      ]);
      expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, false]);
    });

    it('a 2 s gap is an ordinary pause, not a new turn', () => {
      const marked = markSpeakerContinuations([
        row('a', 'cluster-a', { startMs: 0, endMs: 2_000 }),
        row('b', 'cluster-a', { startMs: 4_000, endMs: 6_000 }),
      ]);
      expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, true]);
    });

    it('still bridges exactly at the 8 s bound, and breaks just past it', () => {
      const atBound = markSpeakerContinuations([
        row('a', 'cluster-a', { startMs: 0, endMs: 2_000 }),
        row('b', 'cluster-a', { startMs: 10_000, endMs: 12_000 }), // exactly 8,000ms
      ]);
      expect(atBound.map((r) => !!r.continuesSpeaker)).toEqual([false, true]);

      const pastBound = markSpeakerContinuations([
        row('a', 'cluster-a', { startMs: 0, endMs: 2_000 }),
        row('b', 'cluster-a', { startMs: 10_001, endMs: 12_001 }), // 8,001ms
      ]);
      expect(pastBound.map((r) => !!r.continuesSpeaker)).toEqual([false, false]);
    });

    it('does not affect the unattributed-gap bridge, which keeps its own 750/1200ms bounds', () => {
      // A long-but-still-in-bounds unattributed run must keep bridging: this
      // constant must not have been wired into the wrong path.
      const marked = markSpeakerContinuations([
        row('a', 'cluster-a', { startMs: 0, endMs: 2_000 }),
        row('unknown', null, { startMs: 2_200, endMs: 2_400 }),
        row('c', 'cluster-a', { startMs: 2_600, endMs: 4_000 }),
      ]);
      expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, false, true]);
    });
  });

  it('a late profile heal changes only chrome, never row identity or text', () => {
    const rows = [row('a', 'cluster-a'), row('b', 'cluster-b')];
    const before = markSpeakerContinuations(
      rows,
      new Map([
        ['cluster-a', 'speaker:cluster-a'],
        ['cluster-b', 'speaker:cluster-b'],
      ])
    );
    const after = markSpeakerContinuations(
      rows,
      new Map([
        ['cluster-a', 'profile:known-person'],
        ['cluster-b', 'profile:known-person'],
      ])
    );

    expect(before.map((r) => !!r.continuesSpeaker)).toEqual([false, false]);
    expect(after.map((r) => !!r.continuesSpeaker)).toEqual([false, true]);
    expect(after.map(({ id, text, speakerId }) => ({ id, text, speakerId }))).toEqual(
      rows.map(({ id, text, speakerId }) => ({ id, text, speakerId }))
    );
  });

  it('never marks an unattributed row, which continues nobody', () => {
    // Saying an unattributed row continues the speaker above would assert an
    // identity nothing established — the defect LUM-0205 and LUM-0206 are about.
    const marked = markSpeakerContinuations([row('a', 'spk-a'), row('b', null), row('c', null)]);
    expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, false, false]);
  });

  it('returns the same array when nothing needs marking', () => {
    const rows = [row('a', 'spk-a'), row('b', 'other')];
    expect(markSpeakerContinuations(rows)).toBe(rows);
  });
});

describe('the live tail agrees with the committed finals', () => {
  // `LiveTranscriptPartialLayer.tsx` judges the in-progress tail row against
  // the sentences already committed, separately from the pass that marks a
  // whole array of finals. Two implementations of one boundary question is
  // exactly how LUM-0191 happened, so both now share `stepSpeakerContinuation`
  // — this proves they still agree rather than assuming it from the sharing.
  const committedAndCandidate = (
    committed: Sentence[],
    candidate: Sentence,
    identities?: ReadonlyMap<string, string>
  ) => {
    const tailContinues = stepSpeakerContinuation(
      speakerContinuationStateAfter(committed),
      committed.at(-1) ?? null,
      candidate,
      identities
    ).continues;
    const finalsContinues = !!markSpeakerContinuations([...committed, candidate], identities).at(-1)
      ?.continuesSpeaker;
    return { tailContinues, finalsContinues };
  };

  it('agrees when the candidate bridges a short unattributed gap', () => {
    const committed = [
      row('a', 'cluster-a', { startMs: 0, endMs: 2_000 }),
      row('unknown', null, { startMs: 2_200, endMs: 2_400 }),
    ];
    const candidate = row('tail', 'cluster-a', { startMs: 2_600, endMs: 4_000 });
    const { tailContinues, finalsContinues } = committedAndCandidate(committed, candidate);
    expect(tailContinues).toBe(true);
    expect(finalsContinues).toBe(true);
  });

  it('agrees when the gap is outside the backend envelope', () => {
    const committed = [
      row('a', 'cluster-a', { startMs: 0, endMs: 2_000 }),
      row('unknown', null, { startMs: 3_200, endMs: 3_400 }), // 1,200ms leading gap
    ];
    const candidate = row('tail', 'cluster-a', { startMs: 3_600, endMs: 5_000 });
    const { tailContinues, finalsContinues } = committedAndCandidate(committed, candidate);
    expect(tailContinues).toBe(false);
    expect(finalsContinues).toBe(false);
  });

  it('agrees across a walked-back run of several unattributed rows', () => {
    const committed = [
      row('a', 'cluster-a', { startMs: 0, endMs: 2_000 }),
      row('u1', null, { startMs: 2_100, endMs: 2_400 }),
      row('u2', null, { startMs: 2_450, endMs: 2_700 }),
    ];
    const candidate = row('tail', 'cluster-a', { startMs: 2_800, endMs: 4_000 });
    const { tailContinues, finalsContinues } = committedAndCandidate(committed, candidate);
    expect(tailContinues).toBe(true);
    expect(finalsContinues).toBe(true);
  });

  it('agrees when a different named speaker sits in between', () => {
    const committed = [
      row('a', 'cluster-a', { startMs: 0, endMs: 2_000 }),
      row('b', 'cluster-b', { startMs: 2_100, endMs: 3_000 }),
    ];
    const candidate = row('tail', 'cluster-a', { startMs: 3_100, endMs: 4_000 });
    const { tailContinues, finalsContinues } = committedAndCandidate(committed, candidate);
    expect(tailContinues).toBe(false);
    expect(finalsContinues).toBe(false);
  });
});
