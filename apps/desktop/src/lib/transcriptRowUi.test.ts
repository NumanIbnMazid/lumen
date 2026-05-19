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
    document.body.appendChild(el);
    el.textContent = 'Hello';
    patchTailTextContent(el, 'Hello world');
    expect(el.textContent).toBe('Hello world');
    el.remove();
  });

  it('replaces text when partial retracts without touching sibling nodes', () => {
    const host = document.createElement('span');
    document.body.appendChild(host);
    const textEl = document.createElement('span');
    const cursor = document.createElement('span');
    cursor.textContent = '|';
    host.append(textEl, cursor);
    textEl.textContent = 'Hello world';
    patchTailTextContent(textEl, 'Hello');
    expect(textEl.textContent).toBe('Hello');
    expect(host.contains(cursor)).toBe(true);
    host.remove();
  });
});
