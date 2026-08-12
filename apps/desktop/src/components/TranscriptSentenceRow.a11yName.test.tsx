// @vitest-environment happy-dom
/**
 * LUM-0194 — a caption row must not read as one run-on word.
 *
 * The row's pieces (timestamp, speaker marker, speaker name, auto-corrected
 * marker) are placed side by side by CSS with nothing between them in the
 * markup. Without separators the accessible name concatenates into
 * "00:08?Unknown speakerAuto-corrected:" and a screen reader fuses two fields
 * into one word. The separators are invisible, so this asserts what assistive
 * technology receives, not how the row looks.
 */
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { type Sentence, speakerColor } from '../lib/transcript.js';
import { projectTranscriptParagraphs } from '../lib/transcriptParagraphs.js';
import { TranscriptParagraph } from './TranscriptParagraph.js';
import { TranscriptSentenceRow } from './TranscriptSentenceRow.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root.unmount());
  container.remove();
});

const sentence: Sentence = {
  id: 'turn-1',
  speakerId: 'sp1',
  startMs: 8_000,
  endMs: 11_000,
  text: 'Alright, let me kick us off.',
  speakerUpdatedAt: null,
  speakerUpdateReason: null,
  isComplete: true,
};

/** Fields that meet with no whitespace, e.g. "speakerAuto" or "sync4". */
const RUN_TOGETHER = /[a-z)\]][A-Z0-9]|[0-9][A-Za-z]/;

function accessibleText(node: Node): string {
  if (node instanceof Element && node.getAttribute('aria-hidden') === 'true') return '';
  if (node.nodeType === Node.TEXT_NODE) return node.textContent ?? '';
  return Array.from(node.childNodes, accessibleText).join('');
}

function renderRow(overrides: Partial<Sentence> = {}) {
  act(() => {
    root.render(
      <TranscriptSentenceRow
        sentence={{ ...sentence, ...overrides }}
        speakerName="Unknown speaker"
        color={speakerColor('sp1', ['sp1'])}
        displayMs={8_000}
        formatTime={() => '00:08'}
        speakerMetaTitle="Unidentified speaker"
        isLatest={false}
        isSpeakingNow={false}
      />
    );
  });
  const header = container.querySelector('header');
  return (header?.textContent ?? '').trim();
}

describe('caption row accessible name (LUM-0194)', () => {
  it('separates the timestamp from the speaker', () => {
    const name = renderRow();
    expect(name).toContain('00:08');
    expect(name).toContain('Unknown speaker');
    expect(name).not.toMatch(RUN_TOGETHER);
  });

  it('separates the speaker from the auto-corrected marker', () => {
    // The marker is the field most damaging to fuse: "speakerAuto-corrected"
    // reads as part of the person's name.
    const name = renderRow({ speakerUpdateReason: 'acoustic_relabel_heal' });
    expect(name).not.toMatch(RUN_TOGETHER);
  });

  it('names a structural article from its single speaker identity and colon', () => {
    const rows: Sentence[] = [
      { ...sentence, id: 'turn-1', turnKey: 'turn-1' },
      {
        ...sentence,
        id: 'turn-2',
        turnKey: 'turn-2',
        startMs: 12_000,
        endMs: 14_000,
        text: 'And I will continue.',
      },
    ];
    const paragraph = projectTranscriptParagraphs(rows)[0];
    if (!paragraph) throw new Error('expected paragraph');

    act(() => {
      root.render(
        <TranscriptParagraph
          paragraph={paragraph}
          getLineProps={({ sentence: row }) => ({
            sentence: row,
            speakerName: 'Unknown speaker',
            color: speakerColor('sp1', ['sp1']),
            displayMs: row.startMs,
            formatTime: (ms) => `00:${String(ms / 1_000).padStart(2, '0')}`,
            isLatest: false,
            isSpeakingNow: false,
          })}
        />
      );
    });

    const article = container.querySelector('article');
    const header = container.querySelector('header');
    expect(article?.getAttribute('aria-labelledby')).toBe(header?.id);
    // Two lines, so the header also carries the paragraph's time span
    // (LUM-0207 follow-up: a reader mid-paragraph could see only the line
    // they scrolled to, never the whole stretch). The identity and colon
    // stay exactly as before; this asserts the added text is appended after
    // them rather than replacing part of the accessible name.
    expect((header?.textContent ?? '').trim()).toBe('Unknown speaker:00:08–00:12');
    expect(container.querySelectorAll('.lumen-transcript-speaker-name')).toHaveLength(1);
    expect(container.querySelectorAll('.lumen-transcript-turn-colon')).toHaveLength(1);
    expect(container.querySelectorAll('.lumen-transcript-semantic-paragraph')).toHaveLength(1);
  });

  it('programmatically separates metadata, punctuation-free text, and the next child line', () => {
    const rows: Sentence[] = [
      {
        ...sentence,
        id: 'turn-a',
        turnKey: 'turn-a',
        text: 'Words are still arriving',
      },
      {
        ...sentence,
        id: 'turn-b',
        turnKey: 'turn-b',
        startMs: 12_000,
        endMs: 14_000,
        text: 'Next thought has started',
      },
    ];
    const paragraph = projectTranscriptParagraphs(rows)[0];
    if (!paragraph) throw new Error('expected paragraph');

    act(() => {
      root.render(
        <TranscriptParagraph
          paragraph={paragraph}
          getLineProps={({ sentence: row }) => ({
            sentence: row,
            speakerName: 'Unknown speaker',
            color: speakerColor('sp1', ['sp1']),
            displayMs: row.startMs,
            formatTime: (ms) => `00:${String(ms / 1_000).padStart(2, '0')}`,
            isLatest: false,
            isSpeakingNow: false,
          })}
        />
      );
    });

    const paragraphElement = container.querySelector('p');
    if (!paragraphElement) throw new Error('expected semantic paragraph');
    const textStream = accessibleText(paragraphElement).replace(/\s+/g, ' ').trim();
    expect(textStream).toBe('00:08, Words are still arriving; 00:12, Next thought has started');
    expect(textStream).not.toMatch(RUN_TOGETHER);
    expect(container.textContent?.match(/Unknown speaker/g)).toHaveLength(1);

    const unknownRows = rows.map((row) => ({ ...row, speakerId: null }));
    const unknownParagraphs = projectTranscriptParagraphs(unknownRows);
    act(() => {
      root.render(
        unknownParagraphs.map((unknownParagraph) => (
          <TranscriptParagraph
            key={unknownParagraph.key}
            paragraph={unknownParagraph}
            getLineProps={({ sentence: row }) => ({
              sentence: row,
              speakerName: 'Unknown speaker',
              color: speakerColor(null, []),
              displayMs: row.startMs,
              formatTime: (ms) => `00:${String(ms / 1_000).padStart(2, '0')}`,
              isLatest: false,
              isSpeakingNow: false,
            })}
          />
        ))
      );
    });
    expect(container.querySelectorAll('article')).toHaveLength(2);
    expect(container.querySelectorAll('.lumen-transcript-speaker-name')).toHaveLength(2);
  });
});
