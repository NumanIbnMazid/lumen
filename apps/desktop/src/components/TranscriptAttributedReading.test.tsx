// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { type Sentence, speakerColor } from '../lib/transcript.js';
import { reflowParagraphDisplayLines } from '../lib/transcriptParagraphReflow.js';
import { projectTranscriptParagraphs } from '../lib/transcriptParagraphs.js';
import { TranscriptParagraph } from './TranscriptParagraph.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const host = document.createElement('div');
document.body.appendChild(host);
let root = createRoot(host);
afterEach(() => {
  act(() => root.unmount());
  root = createRoot(host);
});
function source(
  id: string,
  text: string,
  startMs: number,
  owner: string | null = 'voice-a'
): Sentence {
  return {
    id,
    turnKey: id,
    text,
    startMs,
    endMs: startMs + 900,
    speakerId: owner,
    speakerUpdatedAt: null,
    speakerUpdateReason: null,
    isComplete: /[.!?]$/.test(text),
    ownershipSpans: [
      { id, segmentIds: [id], turnKey: id, text, startMs, endMs: startMs + 900, speakerId: owner },
    ],
  };
}
function render(rows: Sentence[]) {
  const onOpen = vi.fn();
  const onOpenBlock = vi.fn();
  act(() =>
    root.render(
      projectTranscriptParagraphs(rows).map((paragraph) => (
        <TranscriptParagraph
          key={paragraph.key}
          paragraph={paragraph}
          getLineProps={(line) => ({
            sentence: line.sentence,
            speakerName: 'Example speaker',
            speakerNameForId: () => 'Example speaker',
            color: speakerColor(null, []),
            displayMs: line.sentence.startMs,
            formatTime: String,
            isLatest: false,
            isSpeakingNow: false,
            speakerCorrection: { openSentenceId: null, onOpen, onOpenBlock },
          })}
        />
      ))
    )
  );
  return { onOpen, onOpenBlock };
}

describe('modern attributed speech reads as speaker turns', () => {
  it.each(['daybreak', 'midnight'])('reads three source chunks as one sentence in %s', (theme) => {
    document.documentElement.dataset.theme = theme;
    const rows = [
      source('one', 'We can review', 0),
      source('two', 'the café proposal', 1000),
      source('three', 'after lunch.', 2000),
    ];
    const original = JSON.stringify(rows);
    render(rows);
    expect(host.querySelectorAll('article')).toHaveLength(1);
    expect(host.querySelectorAll('.lumen-transcript-speaker-name')).toHaveLength(1);
    expect(host.querySelectorAll('.lumen-transcript-paragraph-line-text')).toHaveLength(1);
    expect(host.querySelector('.lumen-transcript-paragraph-line-text')?.textContent).toBe(
      'We can review the café proposal after lunch.'
    );
    expect(host.querySelectorAll('[aria-label^="Correct Example speaker at"]')).toHaveLength(0);
    expect(JSON.stringify(rows)).toBe(original);
  });

  it('keeps each original source correction reachable after reading-line reflow', () => {
    const { onOpen } = render([
      source('one', 'We can review', 0),
      source('two', 'the proposal.', 1000),
    ]);
    const toggle = host.querySelector<HTMLButtonElement>(
      '[aria-label="Correct part of this turn"]'
    );
    expect(toggle).not.toBeNull();
    act(() => toggle?.click());
    const actions = host.querySelectorAll<HTMLButtonElement>(
      '[aria-label^="Correct Example speaker at"]'
    );
    expect(actions).toHaveLength(2);
    act(() => actions[1]?.click());
    // A slice says it is one: its picker must not start with every line ticked.
    expect(onOpen).toHaveBeenCalledWith(
      expect.objectContaining({ id: 'two', startMs: 1000, endMs: 1900, text: 'the proposal.' }),
      expect.anything(),
      'slice'
    );
  });

  it('offers no part to correct on a line of one slice, only the line itself', () => {
    render([source('one', 'We can review the proposal.', 0)]);
    expect(host.querySelector('[aria-label="Correct part of this turn"]')).toBeNull();
    expect(host.textContent).not.toContain('Correct a part');
    expect(
      host.querySelector('[aria-label^="Example speaker. Change speaker for transcript line 1"]')
    ).not.toBeNull();
  });

  it('keeps different identities separate even when they share a display name', () => {
    render([source('one', 'First voice', 0), source('two', 'another voice.', 1000, 'voice-b')]);
    expect(host.querySelectorAll('article')).toHaveLength(2);
  });

  it('does not merge distinct acoustic identities through a shared profile alias', () => {
    const rows = [
      source('one', 'First voice', 0),
      source('two', 'another voice.', 1000, 'voice-b'),
    ];
    const identities = new Map([
      ['voice-a', 'profile-shared'],
      ['voice-b', 'profile-shared'],
    ]);
    expect(projectTranscriptParagraphs(rows, identities)).toHaveLength(2);
  });

  it('does not join unknown or mixed ownership into a surrounding named turn', () => {
    const mixed = source('mixed', 'Mixed words', 1000);
    const first = mixed.ownershipSpans?.[0];
    if (!first) throw new Error('Missing synthetic source span');
    mixed.ownershipSpans = [
      { ...first, text: 'Mixed', speakerId: 'voice-a' },
      { ...first, id: 'other', text: ' words', speakerId: 'voice-b' },
    ];
    for (const middle of [mixed, source('unknown', 'uncertain', 1000, null)]) {
      const paragraphs = projectTranscriptParagraphs([
        source('one', 'First', 0),
        middle,
        source('three', 'last.', 2000),
      ]);
      expect(paragraphs).toHaveLength(3);
      expect(
        paragraphs.flatMap((p) => reflowParagraphDisplayLines(p.lines)).map((line) => line.text)
      ).toEqual(['First', middle.text, 'last.']);
    }
  });
});
