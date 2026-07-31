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
});
