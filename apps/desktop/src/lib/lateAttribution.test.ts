import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { type GroupingCache, regroupIncrementally } from './incrementalGrouping.js';
import { groupIntoSentencesWithSpans } from './transcript.js';

/**
 * LUM-0202 — reported from a live Speechmatics session:
 *
 * > New transcriptions are appearing under unknown speaker and then jumping
 * > back to previous line to accurate speaker.
 *
 * Words arrive before the speaker engine has resolved a voice, open their own
 * row because null is not the previous row's speaker, and are then merged away
 * when attribution assigns them that same speaker. The reader watches text they
 * are part-way through move up a line.
 */

function segment(
  payload: Partial<TranscriptSegment> & Pick<TranscriptSegment, 'id'>
): TranscriptSegment {
  return {
    meeting_id: 'm',
    start_ms: 0,
    end_ms: 0,
    text: '',
    language: null,
    speaker_id: null,
    ...payload,
  };
}

const EMPTY: GroupingCache = { segments: [], sentences: [], firstSegmentIndex: [] };

/** The previous turn, already attributed and on screen. */
const ESTABLISHED = segment({
  id: 'a1',
  text: 'That covers the release status.',
  start_ms: 0,
  end_ms: 4_000,
  speaker_id: 'spk-1',
});

/** The words that arrive before attribution catches up. */
const arriving = (speakerId: string | null) =>
  segment({
    id: 'b1',
    text: 'And the migration is on track.',
    start_ms: 4_100,
    end_ms: 7_000,
    speaker_id: speakerId,
  });

describe('late attribution', () => {
  it('leaves words on the line they were drawn on when the speaker resolves to the previous one', () => {
    // Frame 1: the words arrive unattributed and are drawn on their own row.
    let cache = regroupIncrementally(EMPTY, [ESTABLISHED]);
    cache = regroupIncrementally(cache, [ESTABLISHED, arriving(null)]);

    expect(cache.sentences.length, 'the unattributed words did not get their own row').toBe(2);
    const drawnOnRow = cache.sentences[1];
    expect(drawnOnRow?.text).toContain('And the migration is on track.');
    expect(drawnOnRow?.speakerId).toBeNull();

    // Frame 2: attribution lands and says those words belong to the speaker who
    // was already talking. This is the moment the reporter sees them jump.
    cache = regroupIncrementally(cache, [ESTABLISHED, arriving('spk-1')]);

    expect(
      cache.sentences.length,
      'the row was dissolved into the one above it — the words moved'
    ).toBe(2);
    expect(cache.sentences[1]?.text).toContain('And the migration is on track.');
    expect(cache.sentences[1]?.speakerId, 'the row kept its place but not its new name').toBe(
      'spk-1'
    );
    expect(cache.sentences[0]?.text, 'the words were absorbed into the previous row').not.toContain(
      'And the migration is on track.'
    );
  });

  it('still starts a new row when attribution resolves to a different speaker', () => {
    let cache = regroupIncrementally(EMPTY, [ESTABLISHED]);
    cache = regroupIncrementally(cache, [ESTABLISHED, arriving(null)]);
    cache = regroupIncrementally(cache, [ESTABLISHED, arriving('spk-2')]);

    expect(cache.sentences.length).toBe(2);
    expect(cache.sentences[1]?.speakerId).toBe('spk-2');
  });

  it('does not fragment a run of unattributed words into one row each', () => {
    const run = [
      ESTABLISHED,
      ...Array.from({ length: 6 }, (_, index) =>
        segment({
          id: `u${index}`,
          text: `word${index}`,
          start_ms: 4_100 + index * 300,
          end_ms: 4_300 + index * 300,
          speaker_id: null,
        })
      ),
    ];

    let cache = regroupIncrementally(EMPTY, [ESTABLISHED]);
    for (let end = 2; end <= run.length; end++) {
      cache = regroupIncrementally(cache, run.slice(0, end));
    }

    // One established row plus one row for the whole unattributed run.
    expect(cache.sentences.length).toBe(2);
  });

  it('matches a full regroup that is given the same established breaks', () => {
    let cache = regroupIncrementally(EMPTY, [ESTABLISHED]);
    cache = regroupIncrementally(cache, [ESTABLISHED, arriving(null)]);
    cache = regroupIncrementally(cache, [ESTABLISHED, arriving('spk-1')]);

    const full = groupIntoSentencesWithSpans(
      [ESTABLISHED, arriving('spk-1')],
      new Set(cache.firstSegmentIndex)
    );
    expect(cache.sentences.map((s) => s.text)).toEqual(full.sentences.map((s) => s.text));
    expect(cache.sentences.map((s) => s.speakerId)).toEqual(full.sentences.map((s) => s.speakerId));
  });
});
