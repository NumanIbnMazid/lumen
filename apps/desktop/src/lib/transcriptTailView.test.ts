import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { type Sentence, mergePartialIntoSentences } from './transcript.js';
import { resolveTailViewState, sentencesWithPartial } from './transcriptTailView.js';

const finals: Sentence[] = [
  {
    id: 's1',
    speakerId: 'sp1',
    startMs: 0,
    endMs: 500,
    text: 'Hello',
    speakerUpdatedAt: null,
    speakerUpdateReason: null,
    isComplete: true,
  },
  {
    id: 's2',
    speakerId: 'sp1',
    startMs: 500,
    endMs: 1000,
    text: 'How are',
    speakerUpdatedAt: null,
    speakerUpdateReason: null,
    isComplete: false,
  },
];

const partial: TranscriptSegment = {
  id: 'partial:m1',
  meeting_id: 'm1',
  start_ms: 1000,
  end_ms: 1200,
  text: 'you',
  language: 'en',
  speaker_id: 'sp1',
};

describe('resolveTailViewState', () => {
  it('returns merge when partial continues incomplete last row', () => {
    const state = resolveTailViewState(finals, partial);
    expect(state.kind).toBe('merge');
    if (state.kind === 'merge') {
      expect(state.rowIndex).toBe(1);
      expect(state.mergedText).toBe('How are you');
    }
  });

  it('returns append when partial starts a new tail row', () => {
    const state = resolveTailViewState(finals, {
      ...partial,
      speaker_id: 'sp2',
      text: 'Goodbye',
    });
    expect(state.kind).toBe('append');
  });

  it('sentencesWithPartial matches mergePartialIntoSentences', () => {
    expect(sentencesWithPartial(finals, partial)).toEqual(
      mergePartialIntoSentences(finals, partial)
    );
  });
});
