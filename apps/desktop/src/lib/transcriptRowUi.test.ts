import { describe, expect, it } from 'vitest';
import {
  patchTailTextContent,
  patchTailVisibility,
  transcriptSentenceTextClass,
} from './transcriptRowUi.js';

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
  it('keeps Bangla vowel signs and conjuncts in one text node as a hypothesis changes', () => {
    const el = document.createElement('span');
    document.body.appendChild(el);
    try {
      for (const hypothesis of ['ব', 'বি', 'বিদ', 'বিদ্', 'বিদ্য', 'বিদ্যা', 'বৃষ্টি']) {
        patchTailTextContent(el, hypothesis);
        expect(el.childNodes).toHaveLength(1);
        expect(el.firstChild?.textContent).toBe(hypothesis);
      }
    } finally {
      el.remove();
    }
  });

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

describe('patchTailVisibility', () => {
  it('removes an empty live tail from layout and accessibility', () => {
    const wrapper = document.createElement('div');
    patchTailVisibility(wrapper, '   ');
    expect(wrapper.hidden).toBe(true);
    expect(wrapper.getAttribute('aria-hidden')).toBe('true');

    patchTailVisibility(wrapper, 'new words');
    expect(wrapper.hidden).toBe(false);
    expect(wrapper.hasAttribute('aria-hidden')).toBe(false);
  });
});
