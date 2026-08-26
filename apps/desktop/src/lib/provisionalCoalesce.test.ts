import { describe, expect, it } from 'vitest';
import { type Sentence, groupIntoSentences } from './transcript.js';
import { coalesceTrailingProvisionalTurn } from './transcriptTailView.js';

/**
 * LUM-0202, second mechanism — and the mechanism is gone.
 *
 * Sticky row breaks fixed the grouping path. This one ran *after* grouping, at
 * display time, and produced the same visible result by a different route: a
 * short unattributed run sitting between two confirmed turns of the same speaker
 * was folded into the row above it. The reader watched the words they were
 * part-way through move up a line the moment the next turn landed.
 *
 * It existed so an attribution hole does not sit on screen as a permanent unknown
 * row (LUM-0134). That intent was real. Both of its actions were not: relabelling
 * the run writes a neighbour's id onto speech the engine never attributed, and
 * merging the run puts those words inside the neighbour's row where they are read
 * under the neighbour's name. Measured while it was live: it renamed A's
 * 96.3-98.4 s interjection to "Speaker 2" on two of the three committed captures,
 * from a vendor final carrying `speaker_id = null` on all three.
 *
 * `coalesceTrailingProvisionalTurn` now returns its input unchanged, because the
 * question moved to where the evidence is — `resolveTurnIdentities` asks the same
 * two-sided question of the vendor **finals**, before any row is drawn, so a hole
 * one speaker's own talk surrounds never becomes a separate row and there is
 * nothing left to heal at display time.
 *
 * ---
 *
 * Two assertions here were inverted by the unit that changed grouping and marked
 * `it.fails`, because the contract they stated was correct and unreachable from
 * that unit's files: the fix was in `transcriptTailView.ts`, which it did not
 * own. Both now hold, so the markers are gone. That is the whole purpose of an
 * `it.fails` — it fails loudly the moment somebody closes the gap and forgets the
 * marker, and this is that moment. Their bodies are unchanged; only the marker
 * moved.
 */

function sentence(payload: Partial<Sentence> & Pick<Sentence, 'id' | 'text'>): Sentence {
  return {
    speakerId: null,
    startMs: 0,
    endMs: 0,
    isComplete: true,
    speakerUpdatedAt: null,
    speakerUpdateReason: null,
    ...payload,
  };
}

const isProvisional = (speakerId: string | null) => speakerId === null;

describe('a short unattributed run between two turns by the same speaker', () => {
  const rows = [
    sentence({
      id: 'a',
      text: 'That covers the release status.',
      speakerId: 'spk-1',
      startMs: 0,
      endMs: 4_000,
    }),
    sentence({
      id: 'b',
      text: 'And the migration.',
      speakerId: null,
      startMs: 4_100,
      endMs: 5_000,
    }),
    sentence({
      id: 'c',
      text: 'Anything else before we close?',
      speakerId: 'spk-1',
      startMs: 5_100,
      endMs: 8_000,
    }),
  ];

  it('keeps its own row instead of being folded into the one above', () => {
    const result = coalesceTrailingProvisionalTurn(rows, isProvisional);

    expect(result.length, 'the unattributed row was dissolved — its words moved up a line').toBe(3);
    expect(result[1]?.text).toContain('And the migration.');
    expect(result[0]?.text, 'the words were absorbed into the previous row').not.toContain(
      'And the migration.'
    );
  });

  // Inverted. The old assertion was
  // `expect(result[1]?.speakerId, 'an attribution hole surrounded by one speaker
  // should take that speaker').toBe('spk-1')`.
  //
  // Why it was chosen: an unresolved word receives no later correction event
  // when local acoustic evidence never covered it, so without healing it read
  // "Identifying…" forever, and a hole between two turns by the same person
  // looked like the safest possible guess (LUM-0205, LUM-0134).
  //
  // Why it is now wrong: adjacency is not evidence of identity. "A talks, B says
  // yeah, A continues" is the ordinary shape of a backchannel, and it is exactly
  // when this rule fires. The engine having *no* opinion is not the engine
  // saying "same speaker"; it is most often the first second of somebody else.
  // Both faces the owner reported come through here — small chunks landing in
  // another speaker's line, and a short interruption never getting separated.
  it('does not put the surrounding speaker on a row nothing attributed', () => {
    const result = coalesceTrailingProvisionalTurn(rows, isProvisional);
    expect(
      result[1]?.speakerId,
      'an attribution hole was given the surrounding speaker on adjacency alone'
    ).toBeNull();
  });

  it('leaves a run alone when its neighbours disagree about who is speaking', () => {
    const disputed = [
      rows[0] as Sentence,
      rows[1] as Sentence,
      sentence({
        id: 'c',
        text: 'Different voice.',
        speakerId: 'spk-2',
        startMs: 5_100,
        endMs: 8_000,
      }),
    ];
    const result = coalesceTrailingProvisionalTurn(disputed, isProvisional);
    expect(result.length).toBe(3);
    expect(result[1]?.speakerId, 'a disputed hole must not be guessed').toBeNull();
  });
});

/**
 * The gap every test in this file shared until now: they all pass
 * `speakerId === null`, and production passes `isProvisionalRowSpeaker`, which
 * is also true for a row the engine *did* attribute to a distinct voice it
 * cannot yet name. So the rule the app actually runs had never been exercised.
 *
 * This is not hypothetical. The fresh AMI capture has six engine clusters for
 * four real people, two of them unpromoted and owning rows.
 */
describe('a short run that the engine attributed to a voice it cannot name', () => {
  // The label a reader sees is what makes a row provisional, so an unpromoted
  // cluster is provisional here while still carrying an id — exactly what
  // `isProvisionalRowSpeaker` reports in the app.
  const readerSeesNoName = (speakerId: string | null) =>
    speakerId === null || speakerId === 'cluster-A3';

  const interjection = [
    sentence({
      id: 'a',
      text: 'Do you want to take that one?',
      speakerId: 'spk-ada',
      startMs: 0,
      endMs: 4_000,
    }),
    sentence({
      id: 'b',
      text: 'Yeah.',
      speakerId: 'cluster-A3',
      startMs: 4_100,
      endMs: 5_000,
    }),
    sentence({
      id: 'c',
      text: 'Great, thanks.',
      speakerId: 'spk-ada',
      startMs: 5_100,
      endMs: 8_000,
    }),
  ];

  it('is not given the surrounding speaker’s name', () => {
    const result = coalesceTrailingProvisionalTurn(interjection, readerSeesNoName);

    expect(result.length, 'the interjection was dissolved into the row above').toBe(3);
    expect(result[1]?.speakerId, 'one person’s words were put under another person’s name').toBe(
      'cluster-A3'
    );
  });

  it('keeps the voice tag that tells unnamed people apart', () => {
    // The tag is resolved from the rendered row's speaker id (LUM-0134), so
    // rewriting the id erased the only signal that this was somebody else.
    const result = coalesceTrailingProvisionalTurn(interjection, readerSeesNoName);
    expect(result[1]?.speakerId).not.toBe(result[0]?.speakerId);
    expect(result[1]?.speakerId).not.toBe(result[2]?.speakerId);
  });

  // Inverted, and this is the one the plan named. The old assertion was
  // `expect(result[1]?.speakerId, 'an id-less hole still takes the surrounding
  // speaker').toBe('spk-ada')`, under the title "still folds a genuine
  // attribution hole in the same shape".
  //
  // Why it was chosen: the guard above stops the fold renaming a row that
  // carries a *cluster* id, and this test was written to prove that guard cost
  // LUM-0205 nothing — a row with no id at all was held to have no competing
  // claim, so healing it from its neighbours "invents nothing", and all 21
  // unattributed rows on the AMI capture were that case.
  //
  // Why it is now wrong: "no competing claim" was the mistake. An id-less row is
  // not an empty slot waiting to be filled by whoever is nearby; it is a stretch
  // of speech the engine could not place, and the words in it are routinely
  // another person's. In this test's own scenario B says "Yeah." between two of
  // Ada's turns, and the old expectation printed Ada's name over B's word — the
  // same defect the guard directly above it exists to prevent, distinguished
  // only by whether the engine had managed to mint a cluster yet. This is the
  // reversal of previously-accepted behaviour (LUM-0205) that the owner has to
  // be told about explicitly.
  it('does not put the surrounding speaker on an id-less interjection', () => {
    const hole = [
      interjection[0] as Sentence,
      sentence({ id: 'b', text: 'Yeah.', speakerId: null, startMs: 4_100, endMs: 5_000 }),
      interjection[2] as Sentence,
    ];
    const result = coalesceTrailingProvisionalTurn(hole, readerSeesNoName);
    expect(
      result[1]?.speakerId,
      "one person's word was put under another person's name because nothing had attributed it yet"
    ).toBeNull();
  });
});

describe('a run that continues an unfinished sentence', () => {
  // Inverted, and it is the last thing the fold did. The old assertion was
  // `expect(result.length).toBe(1)` with the three rows joined into
  // `'Board. And we do not have many items . Uh , and I might be able to do
  // one.'`, under the title "is merged, because its pieces do not stand alone as
  // rows".
  //
  // Why it was chosen: the row above has not finished a sentence, so the
  // unresolved words are the middle of a split utterance, and left apart they
  // render as a row reading ". Uh" and another starting with a comma. Merging
  // repaired that, and it was argued to relocate nothing because all three rows
  // were one person's utterance anyway.
  //
  // Why it is now wrong, in two parts. The repair is real but it is not this
  // layer's: `resolveTurnIdentities` keeps a hole inside the turn around it when
  // the engine named the same speaker on both sides, which is this scenario, so
  // grouping never produces the three rows and there is nothing to rejoin. And
  // the "relocates nothing" argument only holds when the run really is that
  // speaker's — the merge asserted it, never checked it, and on the committed
  // captures the words in an unattributed final are routinely somebody else's.
  // What is left for the fold is the case where the engine named *different*
  // people either side of the hole, and merging there is precisely the defect:
  // one person's words inside another person's row, under their name.
  it('is left alone, because merging it asserts whose words they are', () => {
    const rows = [
      sentence({
        id: 'a',
        text: 'Board. And we do not have many items',
        speakerId: 'spk-1',
        startMs: 0,
        endMs: 6_000,
        isComplete: false,
      }),
      sentence({ id: 'b', text: '. Uh', speakerId: null, startMs: 6_000, endMs: 7_000 }),
      sentence({
        id: 'c',
        text: ', and I might be able to do one.',
        speakerId: 'spk-1',
        startMs: 7_000,
        endMs: 12_000,
      }),
    ];

    const result = coalesceTrailingProvisionalTurn(rows, isProvisional);

    expect(result.length, 'the fold merged rows again').toBe(3);
    expect(result[1]?.text).toBe('. Uh');
    expect(result[1]?.speakerId, 'the fragment was given the surrounding name').toBeNull();
  });

  it('never sees this shape from the grouper in the first place', () => {
    // Where the repair actually lives now. The same three vendor finals, grouped:
    // the hole is inside one stretch of spk-1's talk, so it stays in that turn and
    // no row reading ". Uh" is ever drawn.
    const grouped = groupIntoSentences([
      {
        meeting_id: 'm',
        id: 'a',
        text: 'Board. And we do not have many items',
        language: null,
        speaker_id: 'spk-1',
        start_ms: 0,
        end_ms: 6_000,
      },
      {
        meeting_id: 'm',
        id: 'b',
        text: '. Uh',
        language: null,
        speaker_id: null,
        start_ms: 6_000,
        end_ms: 7_000,
      },
      {
        meeting_id: 'm',
        id: 'c',
        text: ', and I might be able to do one.',
        language: null,
        speaker_id: 'spk-1',
        start_ms: 7_000,
        end_ms: 12_000,
      },
    ]);
    expect(grouped.map((row) => [row.speakerId, row.text])).toEqual([
      ['spk-1', 'Board. And we do not have many items . Uh , and I might be able to do one.'],
    ]);
  });
});
