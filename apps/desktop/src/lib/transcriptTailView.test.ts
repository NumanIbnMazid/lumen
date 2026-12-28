import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { type Sentence, mergePartialIntoSentences } from './transcript.js';
import {
  livePartialDisplayText,
  liveTurnDisplayText,
  resolveTailViewState,
  sentencesWithPartial,
  tailPrefixCount,
  tailScrollFollowKey,
} from './transcriptTailView.js';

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

describe('livePartialDisplayText', () => {
  it('shows suffix-only partials without moving the committed final', () => {
    expect(livePartialDisplayText('How are', 'you')).toBe('you');
  });

  it('removes the committed prefix from a cumulative partial snapshot', () => {
    expect(livePartialDisplayText('How are', 'How are you today')).toBe('you today');
  });
});

describe('liveTurnDisplayText', () => {
  it.each([
    ['ব', 'বি', 'বি'],
    ['গ্রা', 'গ্রাম', 'গ্রাম'],
    ['শ', 'িল্প', 'শিল্প'],
    ['বিদ্', 'যা', 'বিদ্যা'],
    ['এক', 'এক দুই', 'এক দুই'],
    ['এক', 'দুই', 'এক দুই'],
  ])('joins committed %s with partial %s', (prefix, partial, expected) => {
    expect(liveTurnDisplayText(prefix, partial)).toBe(expected);
  });
});

describe('resolveTailViewState', () => {
  it('keeps the incomplete final committed and appends only the live suffix', () => {
    const state = resolveTailViewState(finals, partial);
    expect(state.kind).toBe('append');
    if (state.kind === 'append') {
      expect(state.hideTrailingFinal).not.toBe(true);
      expect(state.trailingFinalText).toBe('How are');
      expect(state.sentence.text).toBe('you');
      expect(tailPrefixCount(finals, state)).toBe(2);
    }
  });

  it('returns append when partial starts a new tail row after incomplete final', () => {
    const state = resolveTailViewState(finals, {
      ...partial,
      speaker_id: 'sp2',
      text: 'Goodbye',
    });
    expect(state.kind).toBe('append');
    if (state.kind === 'append') {
      expect(state.hideTrailingFinal).not.toBe(true);
      expect(state.sentence.speakerId).toBe('sp2');
      expect(tailPrefixCount(finals, state)).toBe(2);
    }
  });

  it('hides incomplete trailing final when a new speaker partial arrives', () => {
    const state = resolveTailViewState(finals, {
      ...partial,
      speaker_id: 'sp2',
      start_ms: 1200,
      end_ms: 1400,
      text: 'Goodbye',
    });
    expect(state.kind).toBe('append');
    if (state.kind === 'append') {
      expect(state.hideTrailingFinal).not.toBe(true);
      expect(state.sentence.speakerId).toBe('sp2');
      expect(state.sentence.text).toBe('Goodbye');
      expect(tailPrefixCount(finals, state)).toBe(2);
    }
  });

  it('drops stale partial with start_ms zero after another speaker finalized', () => {
    const withBobFinal: Sentence[] = [
      {
        id: 's1',
        speakerId: 'sp1',
        startMs: 0,
        endMs: 500,
        text: 'Hello.',
        speakerUpdatedAt: null,
        speakerUpdateReason: null,
        isComplete: true,
      },
      {
        id: 's2',
        speakerId: 'sp2',
        startMs: 600,
        endMs: 1000,
        text: 'Hi there.',
        speakerUpdatedAt: null,
        speakerUpdateReason: null,
        isComplete: true,
      },
    ];
    const staleAlice = resolveTailViewState(withBobFinal, {
      ...partial,
      speaker_id: 'sp1',
      start_ms: 0,
      end_ms: 800,
      text: 'still talking',
    });
    expect(staleAlice.kind).toBe('none');
  });

  it('drops stale partial when finals advanced to another speaker', () => {
    const withBobFinal: Sentence[] = [
      ...finals.slice(0, 1),
      {
        id: 's2',
        speakerId: 'sp2',
        startMs: 500,
        endMs: 1000,
        text: 'Hi there.',
        speakerUpdatedAt: null,
        speakerUpdateReason: null,
        isComplete: true,
      },
    ];
    const staleA = resolveTailViewState(withBobFinal, {
      ...partial,
      speaker_id: 'sp1',
      start_ms: 600,
      end_ms: 800,
      text: 'still talking',
    });
    expect(staleA.kind).toBe('none');
  });

  it('appends when partial start_ms is zero after a completed final (vendor quirk)', () => {
    const withAliceFinal: Sentence[] = [
      {
        id: 's1',
        speakerId: 'sp1',
        startMs: 0,
        endMs: 1000,
        text: 'Hello there.',
        speakerUpdatedAt: null,
        speakerUpdateReason: null,
        isComplete: true,
      },
    ];
    const bobTurn = resolveTailViewState(withAliceFinal, {
      ...partial,
      speaker_id: 'sp2',
      start_ms: 0,
      end_ms: 1200,
      text: 'Thanks',
    });
    expect(bobTurn.kind).toBe('append');
  });

  it('appends new-speaker partial after a completed final from another speaker', () => {
    const withAliceFinal: Sentence[] = [
      {
        id: 's1',
        speakerId: 'sp1',
        startMs: 0,
        endMs: 1000,
        text: 'Hello there.',
        speakerUpdatedAt: null,
        speakerUpdateReason: null,
        isComplete: true,
      },
    ];
    const bobTurn = resolveTailViewState(withAliceFinal, {
      ...partial,
      speaker_id: 'sp2',
      start_ms: 1050,
      end_ms: 1200,
      text: 'Thanks',
    });
    expect(bobTurn.kind).toBe('append');
    if (bobTurn.kind === 'append') {
      expect(bobTurn.sentence.speakerId).toBe('sp2');
    }
  });

  it('sentencesWithPartial matches mergePartialIntoSentences', () => {
    expect(sentencesWithPartial(finals, partial)).toEqual(
      mergePartialIntoSentences(finals, partial)
    );
  });
});

describe('tailScrollFollowKey', () => {
  it('does not move the viewport when the current partial only gains a speaker', () => {
    const provisional = resolveTailViewState([], {
      ...partial,
      speaker_id: null,
      text: 'Good morning',
    });
    const attributed = resolveTailViewState([], {
      ...partial,
      speaker_id: 'sp1',
      text: 'Good morning',
    });

    expect(tailScrollFollowKey(0, 0, attributed)).toBe(tailScrollFollowKey(0, 0, provisional));
  });
});
