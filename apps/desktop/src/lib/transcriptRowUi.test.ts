import { describe, expect, it } from 'vitest';
import { patchTailTextContent, transcriptSentenceTextClass } from './transcriptRowUi.js';

describe('transcriptSentenceTextClass', () => {
  it('marks incomplete sentences as in-flight', () => {
    expect(transcriptSentenceTextClass({ isComplete: false, isSpeakingNow: false })).toContain(
      'transcript-inflight'
    );
  });

  it('omits in-flight styling for complete sentences', () => {
    expect(transcriptSentenceTextClass({ isComplete: true, isSpeakingNow: false })).not.toContain(
      'transcript-inflight'
    );
  });

  it('layers live-tail highlight on the active partial row', () => {
    const cls = transcriptSentenceTextClass({ isComplete: false, isSpeakingNow: true });
    expect(cls).toContain('transcript-inflight');
    expect(cls).toContain('transcript-active');
  });
});

describe('patchTailTextContent', () => {
  it('appends suffix when partial text grows', () => {
    const el = document.createElement('span');
    el.textContent = 'Hello';
    patchTailTextContent(el, 'Hello world');
    expect(el.textContent).toBe('Hello world');
  });
});
