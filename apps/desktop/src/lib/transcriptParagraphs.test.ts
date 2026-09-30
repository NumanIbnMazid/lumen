import { describe, expect, it } from 'vitest';
import { type Sentence, markSpeakerContinuations } from './transcript.js';
import * as transcriptParagraphModule from './transcriptParagraphs.js';
import {
  AWAITING_SPEAKER_OWNER_KEY,
  isBriefUnnamedReply,
  projectTranscriptParagraphs,
  transcriptParagraphLineDomId,
  transcriptParagraphLineKey,
} from './transcriptParagraphs.js';

function line(
  id: string,
  speakerId: string | null,
  index: number,
  overrides: Partial<Sentence> = {}
): Sentence {
  return {
    id,
    turnKey: id,
    speakerId,
    startMs: index * 1_000,
    endMs: index * 1_000 + 900,
    text: `Line ${index}.`,
    speakerUpdatedAt: null,
    speakerUpdateReason: null,
    isComplete: true,
    ...overrides,
  };
}

describe('projectTranscriptParagraphs', () => {
  it('builds a 10,000-line canonical run with linear append/copy work', () => {
    type ProjectionWork = {
      visitedLines: number;
      appendedLines: number;
      copiedLineReferences: number;
    };
    type MeasuredProjection = (
      rows: readonly Sentence[],
      identities?: ReadonlyMap<string, string>
    ) => { paragraphs: ReturnType<typeof projectTranscriptParagraphs>; work: ProjectionWork };
    const measuredProjection = (
      transcriptParagraphModule as typeof transcriptParagraphModule & {
        projectTranscriptParagraphsWithWork?: MeasuredProjection;
      }
    ).projectTranscriptParagraphsWithWork;
    expect(measuredProjection).toBeTypeOf('function');
    if (!measuredProjection) return;

    const rows = Array.from({ length: 10_000 }, (_, index) =>
      line(`turn-${String(index).padStart(32, '0')}`, 'cluster-a', index)
    );
    const { paragraphs, work } = measuredProjection(rows);

    expect(paragraphs).toHaveLength(1);
    expect(paragraphs[0]?.lines).toHaveLength(10_000);
    expect(paragraphs[0]?.lines[0]?.sentence).toBe(rows[0]);
    expect(paragraphs[0]?.lines[9_999]?.sentence).toBe(rows[9_999]);
    expect(work).toMatchObject({
      visitedLines: 10_000,
      appendedLines: 10_000,
    });
    expect(work.copiedLineReferences).toBeLessThanOrEqual(10_000);
    expect(work.visitedLines + work.appendedLines + work.copiedLineReferences).toBeLessThanOrEqual(
      30_000
    );
  });

  it('projects seven adjacent canonical-owner turns into one paragraph without altering rows', () => {
    const rows = Array.from({ length: 7 }, (_, index) =>
      Object.freeze(
        line(
          `turn-${String(index + 1).padStart(32, '0')}`,
          index % 2 === 0 ? 'cluster-a' : 'cluster-b',
          index + 1
        )
      )
    );
    const identities = new Map([
      ['cluster-a', 'profile:known-person'],
      ['cluster-b', 'profile:known-person'],
    ]);

    const paragraphs = projectTranscriptParagraphs(Object.freeze(rows), identities);

    expect(paragraphs).toHaveLength(1);
    expect(paragraphs[0]?.canonicalOwnerKey).toBe('profile:known-person');
    expect(paragraphs[0]?.lines).toHaveLength(7);
    expect(paragraphs[0]?.lines.map(({ sentence }) => sentence)).toEqual(rows);
    for (const [index, projected] of (paragraphs[0]?.lines ?? []).entries()) {
      expect(projected.sentence).toBe(rows[index]);
      expect(projected.key).toBe(rows[index]?.turnKey);
    }
    expect(rows.every((row) => row.continuesSpeaker === undefined)).toBe(true);
  });

  it('hard-splits unknown owners and different canonical profiles', () => {
    const rows = [
      line('turn-a', 'cluster-a', 1),
      line('turn-unknown-a', null, 2),
      line('turn-unknown-b', null, 3),
      line('turn-b', 'cluster-b', 4),
      line('turn-c', 'cluster-c', 5),
    ];
    const paragraphs = projectTranscriptParagraphs(
      rows,
      new Map([
        ['cluster-a', 'profile:alex-a'],
        ['cluster-b', 'profile:alex-b'],
        ['cluster-c', 'profile:alex-b'],
      ])
    );

    expect(paragraphs.map((paragraph) => paragraph.lines.map((item) => item.key))).toEqual([
      ['turn-a'],
      ['turn-unknown-a'],
      ['turn-unknown-b'],
      ['turn-b', 'turn-c'],
    ]);
  });

  it('regroups after a late profile link while line identity, content, and timing stay stable', () => {
    const rows = [
      line('turn-a', 'cluster-a', 1),
      line('turn-b', 'cluster-b', 2),
      line('turn-c', 'cluster-b', 3),
    ];
    const before = projectTranscriptParagraphs(rows);
    const after = projectTranscriptParagraphs(
      rows,
      new Map([
        ['cluster-a', 'profile:known'],
        ['cluster-b', 'profile:known'],
      ])
    );
    const lineContract = (paragraphs: ReturnType<typeof projectTranscriptParagraphs>) =>
      paragraphs.flatMap((paragraph) =>
        paragraph.lines.map(({ key, domId, sentence }) => ({
          key,
          domId,
          text: sentence.text,
          startMs: sentence.startMs,
          endMs: sentence.endMs,
        }))
      );

    expect(before).toHaveLength(2);
    expect(after).toHaveLength(1);
    expect(lineContract(after)).toEqual(lineContract(before));
  });

  it('keeps a partial-to-final replacement on the same immutable line identity', () => {
    const partial = line('turn-live', 'cluster-live', 1, {
      text: 'Words still arriving',
      isComplete: false,
    });
    const final = line('turn-live', 'cluster-live', 1, {
      text: 'Words still arriving.',
      isComplete: true,
    });

    const partialLine = projectTranscriptParagraphs([partial])[0]?.lines[0];
    const finalLine = projectTranscriptParagraphs([final])[0]?.lines[0];

    expect(finalLine?.key).toBe(partialLine?.key);
    expect(finalLine?.domId).toBe(partialLine?.domId);
    expect(finalLine?.sentence.text).toBe('Words still arriving.');
    expect(partial.text).toBe('Words still arriving');
  });
});

describe('transcript paragraph line identity', () => {
  it('prefers the immutable turn key and encodes legacy ids without collisions', () => {
    expect(transcriptParagraphLineKey({ id: 'legacy', turnKey: 'turn-current' })).toBe(
      'turn-current'
    );
    expect(transcriptParagraphLineKey({ id: 'legacy', turnKey: null })).toBe('legacy');
    expect(transcriptParagraphLineDomId('legacy/a')).toBe('transcript-line-legacy_u2f_a');
    expect(transcriptParagraphLineDomId('legacy_u2f_a')).not.toBe(
      transcriptParagraphLineDomId('legacy/a')
    );
  });
});

describe('paragraph continuation (LUM-0192 paragraph lane)', () => {
  /**
   * The reader-visible half of the header-reprint fix: `TranscriptParagraph`
   * needs to know which paragraph resumes the last-named speaker so it can
   * suppress the repeated name/avatar. This projection must *consume* that
   * fact off `Sentence.continuesSpeaker` — computed once, upstream, by
   * `stepSpeakerContinuation`/`markSpeakerContinuations` — never re-derive it.
   */
  it("marks only the paragraph whose first sentence's continuesSpeaker flag is set, without moving any paragraph boundary", () => {
    // Three words, so the unattributed row keeps its own heading: after a brief
    // reply (one or two words) the speaker's name is printed again (LUM-0307).
    const rows = [
      line('a', 'cluster-a', 1),
      line('unknown', null, 2, { text: 'Some unattributed words.' }),
      line('c', 'cluster-a', 3, { continuesSpeaker: true }),
    ];

    const paragraphs = projectTranscriptParagraphs(rows);

    // The unattributed row stays its own distinct block either way — this
    // fact must never absorb or rename it (LUM-0230).
    expect(paragraphs.map((paragraph) => paragraph.lines.map((item) => item.key))).toEqual([
      ['a'],
      ['unknown'],
      ['c'],
    ]);
    expect(paragraphs.map((paragraph) => paragraph.isContinuation)).toEqual([false, false, true]);
  });

  it('never marks the first paragraph of a whole transcript a continuation, through the real continuation pass', () => {
    // The exact bounded-bridge shape `speakerContinuation.test.ts` proves at
    // the flag level ("the same cluster resuming after a short, adjacent
    // unattributed row is not re-headed") — well inside both
    // `BRIDGE_ADJACENCY_GAP_MS` (750ms) and `BRIDGE_MAX_UNATTRIBUTED_RUN_MS`
    // (1,200ms). Run through the real upstream pass here, not a hand-set
    // flag, so this proves the wiring end to end rather than only that the
    // projection trusts whatever it is handed.
    const rows: Sentence[] = [
      line('a', 'cluster-a', 1, { startMs: 0, endMs: 2_000 }),
      line('unknown', null, 2, {
        startMs: 2_200,
        endMs: 2_400,
        text: 'Some unattributed words.',
      }),
      line('c', 'cluster-a', 3, { startMs: 2_600, endMs: 4_000 }),
    ];

    const paragraphs = projectTranscriptParagraphs(markSpeakerContinuations(rows));

    expect(paragraphs).toHaveLength(3);
    expect(paragraphs[0]?.isContinuation).toBe(false);
    expect(paragraphs[1]?.isContinuation).toBe(false);
    expect(paragraphs[2]?.isContinuation).toBe(true);
  });

  it('prints the speaker again after a brief unnamed reply, which sits in one quiet row (LUM-0307)', () => {
    const rows: Sentence[] = [
      line('a', 'cluster-a', 1, { startMs: 0, endMs: 2_000 }),
      line('reply', null, 2, { startMs: 2_200, endMs: 2_400, text: 'Thank you.' }),
      line('c', 'cluster-a', 3, { startMs: 2_600, endMs: 4_000 }),
    ];
    const paragraphs = projectTranscriptParagraphs(markSpeakerContinuations(rows));
    expect(paragraphs.map((paragraph) => paragraph.isContinuation)).toEqual([false, false, false]);
    expect(paragraphs[1] && isBriefUnnamedReply(paragraphs[1])).toBe(true);
  });

  it('never marks a continuation when a genuinely different speaker returns after the gap', () => {
    const rows: Sentence[] = [
      line('a', 'cluster-a', 1, { startMs: 0, endMs: 2_000 }),
      line('unknown', null, 2, { startMs: 2_200, endMs: 2_400 }),
      line('b', 'cluster-b', 3, { startMs: 2_600, endMs: 4_000 }),
    ];

    const paragraphs = projectTranscriptParagraphs(markSpeakerContinuations(rows));

    expect(paragraphs.map((paragraph) => paragraph.isContinuation)).toEqual([false, false, false]);
  });

  it('never lets an unattributed paragraph read as a continuation, even if continuesSpeaker were wrongly set upstream', () => {
    // Cannot happen from the real `stepSpeakerContinuation` (an unattributed
    // row's `continuesSpeaker` is always false, asserted directly in
    // `speakerContinuation.test.ts`'s "never marks an unattributed row"), so
    // this is a second, local guard on LUM-0230's invariant — an unattributed
    // row beats a wrong name — not a shape reachable today.
    const rows = [line('a', null, 1, { continuesSpeaker: true })];

    expect(projectTranscriptParagraphs(rows)[0]?.isContinuation).toBe(false);
  });
});

describe('lines still waiting for a speaker in live captions (LUM-0294)', () => {
  const LIVE = { groupAwaitingSpeaker: true } as const;
  const waiting = (id: string, index: number) =>
    line(id, null, index, { text: `waiting ${index}`, isComplete: false });

  it('share one paragraph instead of one heading per fragment', () => {
    const rows = [waiting('w1', 1), waiting('w2', 2), waiting('w3', 3)];
    const paragraphs = projectTranscriptParagraphs(rows, undefined, LIVE);
    expect(paragraphs).toHaveLength(1);
    expect(paragraphs[0]?.canonicalOwnerKey).toBe(AWAITING_SPEAKER_OWNER_KEY);
    expect(paragraphs[0]?.lines.map((entry) => entry.sentence.id)).toEqual(['w1', 'w2', 'w3']);
    expect(paragraphs[0]?.isContinuation).toBe(false);
  });

  it('never join a named line, even one that continues the same speaker', () => {
    const rows = [
      line('named', 'cluster-a', 1),
      waiting('w1', 2),
      line('named-again', 'cluster-a', 3, { continuesSpeaker: true }),
      waiting('w2', 4),
    ];
    const owners = projectTranscriptParagraphs(rows, undefined, LIVE).map(
      (paragraph) => paragraph.canonicalOwnerKey
    );
    expect(owners).toEqual([
      'speaker:cluster-a',
      AWAITING_SPEAKER_OWNER_KEY,
      'speaker:cluster-a',
      AWAITING_SPEAKER_OWNER_KEY,
    ]);
  });

  it('keep a line the engine withdrew or a reader marked as nobody apart', () => {
    const withdrawn = line('withdrawn', null, 2, {
      speakerUpdatedAt: 50,
      speakerUpdateReason: 'local_row_relabel',
    });
    const markedNobody = line('nobody', null, 3, {
      speakerUpdatedAt: 60,
      speakerUpdateReason: 'manual',
    });
    const rows = [waiting('w1', 1), withdrawn, markedNobody, waiting('w2', 4)];
    const paragraphs = projectTranscriptParagraphs(rows, undefined, LIVE);
    expect(
      paragraphs.map((paragraph) => paragraph.lines.map((entry) => entry.sentence.id))
    ).toEqual([['w1'], ['withdrawn'], ['nobody'], ['w2']]);
    expect(paragraphs[1]?.canonicalOwnerKey).toBeNull();
    expect(paragraphs[2]?.canonicalOwnerKey).toBeNull();
  });

  it('keep a line with several owners apart', () => {
    const mixed = line('mixed', null, 2, {
      ownershipSpans: [
        {
          id: 'mixed-a',
          segmentIds: ['mixed-a'],
          turnKey: 'mixed',
          speakerId: 'cluster-a',
          startMs: 2_000,
          endMs: 2_400,
          text: 'Line ',
        },
        {
          id: 'mixed-b',
          segmentIds: ['mixed-b'],
          turnKey: 'mixed',
          speakerId: null,
          startMs: 2_400,
          endMs: 2_900,
          text: '2.',
        },
      ],
    });
    const paragraphs = projectTranscriptParagraphs(
      [waiting('w1', 1), mixed, waiting('w2', 3)],
      undefined,
      LIVE
    );
    expect(paragraphs).toHaveLength(3);
    expect(paragraphs[1]?.canonicalOwnerKey).toBeNull();
  });

  it('stay one heading each outside live captions, exactly as before', () => {
    const rows = [waiting('w1', 1), waiting('w2', 2)];
    const paragraphs = projectTranscriptParagraphs(rows);
    expect(paragraphs).toHaveLength(2);
    expect(paragraphs.every((paragraph) => paragraph.canonicalOwnerKey === null)).toBe(true);
  });
});

describe('a short unnamed reply (LUM-0307)', () => {
  const alone = (sentence: Sentence) => projectTranscriptParagraphs([sentence])[0];
  const reply = (text: string, overrides: Partial<Sentence> = {}) =>
    line('r', null, 1, { text, ...overrides });

  it('is one or two words that nobody was found for', () => {
    for (const text of [
      'Yes.',
      ' Thank you. ',
      'Go ahead.',
      'Mm-hmm.',
      'Absolutely.',
      'ありがとう',
    ]) {
      const paragraph = alone(reply(text));
      expect(paragraph && isBriefUnnamedReply(paragraph), text).toBe(true);
    }
  });

  it('is not three words (counted as a reader would, in any script), long, or empty', () => {
    for (const text of [
      'Yes, go ahead.',
      '明日の会議で詳しく説明します。',
      'はい、承知しました。明日の会議で詳しく説明します。',
      '...',
      '   ',
    ]) {
      const paragraph = alone(reply(text));
      expect(paragraph && isBriefUnnamedReply(paragraph), text).toBe(false);
    }
  });

  it('is not a named line, or one with any named slice', () => {
    const named = alone(line('n', 'cluster-a', 1, { text: 'Yes.' }));
    expect(named && isBriefUnnamedReply(named)).toBe(false);
    const sliced = alone(
      reply('Yes. Sure.', {
        ownershipSpans: [
          {
            id: 's1',
            segmentIds: ['r'],
            turnKey: 'r',
            speakerId: null,
            startMs: 1_000,
            endMs: 1_400,
            text: 'Yes.',
          },
          {
            id: 's2',
            segmentIds: ['r'],
            turnKey: 'r',
            speakerId: 'cluster-b',
            startMs: 1_400,
            endMs: 1_900,
            text: ' Sure.',
          },
        ],
      })
    );
    expect(sliced && isBriefUnnamedReply(sliced)).toBe(false);
  });

  it('is not a live group of lines still waiting for a speaker', () => {
    const [group] = projectTranscriptParagraphs([reply('Yes.', { isComplete: false })], undefined, {
      groupAwaitingSpeaker: true,
    });
    expect(group?.canonicalOwnerKey).toBe(AWAITING_SPEAKER_OWNER_KEY);
    expect(group && isBriefUnnamedReply(group)).toBe(false);
  });

  it('stays its own paragraph between two named ones', () => {
    const paragraphs = projectTranscriptParagraphs([
      line('a', 'cluster-a', 1),
      reply('Yes.'),
      line('b', 'cluster-a', 3),
    ]);
    expect(paragraphs.map((paragraph) => paragraph.lines.length)).toEqual([1, 1, 1]);
    expect(paragraphs.map((paragraph) => isBriefUnnamedReply(paragraph))).toEqual([
      false,
      true,
      false,
    ]);
  });
});
