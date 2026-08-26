// @vitest-environment happy-dom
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

const baseSentence: Sentence = {
  id: 'turn-2',
  speakerId: 'sp1',
  startMs: 4_000,
  endMs: 7_000,
  text: 'And this stays in the same turn.',
  speakerUpdatedAt: null,
  speakerUpdateReason: null,
  isComplete: true,
};
const color = speakerColor('sp1', ['sp1']);
const formatTime = () => '00:04';

function renderRow(continuesSpeaker: boolean) {
  act(() => {
    root.render(
      <TranscriptSentenceRow
        sentence={{ ...baseSentence, continuesSpeaker }}
        speakerName="Speaker 1"
        color={color}
        displayMs={4_000}
        formatTime={formatTime}
        isLatest={false}
        isSpeakingNow={false}
      />
    );
  });
}

describe('TranscriptSentenceRow continuation memoization', () => {
  it('removes repeated speaker chrome when only continuation state changes', () => {
    renderRow(false);
    expect(container.querySelector('.lumen-transcript-speaker-name')?.textContent).toBe(
      'Speaker 1'
    );
    expect(container.querySelector('.lumen-transcript-turn-dot')).not.toBeNull();

    renderRow(true);

    expect(container.querySelector('.lumen-transcript-speaker-name')).toBeNull();
    expect(container.querySelector('.lumen-transcript-turn-dot')).toBeNull();
    expect(container.querySelector('.lumen-transcript-turn-colon')).toBeNull();
    expect(container.querySelector('.lumen-transcript-time')?.textContent).toBe('00:04');
    expect(container.textContent).not.toContain('Speaker 1');
    expect(container.textContent).toContain('And this stays in the same turn.');
  });
});
