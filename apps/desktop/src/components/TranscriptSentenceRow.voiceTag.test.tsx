// @vitest-environment happy-dom
/**
 * LUM-0134 — "Two concurrent unnamed live speakers are distinguishable without
 * colour."
 *
 * During the live unnamed phase every row resolves to the identical literal
 * label `Unknown speaker`, so before this change the ONLY difference between
 * two people's rows was the hue of a 7 px `aria-hidden` dot: invisible to
 * colour-vision-deficient users, and silent to screen readers.
 */
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { UNKNOWN_SPEAKER_LABEL, speakerCaptionName } from '../lib/speakerDisplay.js';
import { type Sentence, speakerColor } from '../lib/transcript.js';
import { voiceTagForSpeaker } from '../lib/voiceTag.js';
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

function sentence(id: string, speakerId: string | null): Sentence {
  return {
    id,
    speakerId,
    startMs: 0,
    endMs: 1_000,
    text: `text for ${id}`,
    speakerUpdatedAt: null,
    speakerUpdateReason: null,
    isComplete: true,
  };
}

const formatTime = () => '00:00';

/** Renders the live-caption row shape: two turns, neither speaker promoted. */
function renderTwoUnnamedTurns(tagOrder: string[] = ['spk-1', 'spk-2']) {
  const speakerMap = new Map<string, string>();
  const numberingOrder: string[] = []; // backend has promoted nobody yet
  act(() =>
    root.render(
      ['spk-1', 'spk-2'].map((sid, i) => (
        <TranscriptSentenceRow
          key={sid}
          sentence={sentence(`s${i}`, sid)}
          speakerName={speakerCaptionName(sid, speakerMap, numberingOrder)}
          color={speakerColor(sid, numberingOrder)}
          voiceTag={voiceTagForSpeaker(sid, tagOrder)}
          displayMs={0}
          formatTime={formatTime}
          isLatest={false}
          isSpeakingNow={false}
          size="sm"
        />
      ))
    )
  );
  return Array.from(container.querySelectorAll<HTMLElement>('[data-voice-tag]'));
}

describe('TranscriptSentenceRow voice tag (LUM-0134)', () => {
  it('gives two concurrent unnamed speakers different markers', () => {
    const markers = renderTwoUnnamedTurns();
    expect(markers).toHaveLength(2);
    expect(markers[0]?.textContent).toBe('A');
    expect(markers[1]?.textContent).toBe('B');
    expect(markers[0]?.textContent).not.toBe(markers[1]?.textContent);
  });

  it('distinguishes them with no colour information at all', () => {
    const markers = renderTwoUnnamedTurns();
    // Strip every colour the row painted, the way a colour-blind user or a
    // forced-colours/high-contrast mode effectively does.
    for (const el of container.querySelectorAll<HTMLElement>('*')) {
      el.style.removeProperty('color');
      el.style.removeProperty('background');
      el.style.removeProperty('border-color');
    }
    const shapes = markers.map((el) => el.textContent);
    expect(new Set(shapes).size).toBe(2);
  });

  it('does not paint the letter itself in the speaker palette colour', () => {
    // Only the ring takes the accent; the glyph stays neutral.
    //
    // The earlier note here claimed these slots "sit near 3.5:1" and that this is
    // "acceptable for the 13 px bold name". Both halves were wrong: the worst slot
    // measured 2.10:1, and WCAG large text starts at 18.66 px bold, so 13 px bold
    // gets no exemption and is held to 4.5:1 like any body string. The palette has
    // since been re-derived so every slot clears 4.5:1 (LUM-0164). The glyph stays
    // neutral regardless — it is 9 px, the smallest ink in the row.
    const markers = renderTwoUnnamedTurns();
    for (const el of markers) {
      expect(el.style.color).toBe('');
      expect(el.style.borderColor).not.toBe('');
    }
  });

  it('announces the marker to screen readers (the dot it replaces was aria-hidden)', () => {
    const markers = renderTwoUnnamedTurns();
    expect(markers[0]?.getAttribute('role')).toBe('img');
    expect(markers[0]?.getAttribute('aria-label')).toBe('Voice A');
    expect(markers[1]?.getAttribute('aria-label')).toBe('Voice B');
    for (const el of markers) expect(el.getAttribute('aria-hidden')).toBeNull();
    // The colourless dot is gone from these rows — the marker took its slot.
    expect(container.querySelector('.lumen-transcript-turn-dot')).toBeNull();
  });

  it('does NOT rename the speaker — the label stays "Unknown speaker"', () => {
    renderTwoUnnamedTurns();
    const names = Array.from(container.querySelectorAll('.lumen-transcript-speaker-name')).map(
      (el) => el.textContent
    );
    expect(names).toEqual([UNKNOWN_SPEAKER_LABEL, UNKNOWN_SPEAKER_LABEL]);
    // No "Speaker N" leaks in: numbering is reserved for promoted speakers.
    for (const el of container.querySelectorAll('[data-voice-tag]')) {
      expect(el.textContent).not.toMatch(/\d/);
    }
  });

  it('keeps a named row untouched — the name already distinguishes it', () => {
    act(() =>
      root.render(
        <TranscriptSentenceRow
          sentence={sentence('s1', 'spk-1')}
          speakerName="Rashid Khan"
          color={speakerColor('spk-1', ['spk-1'])}
          voiceTag="A"
          displayMs={0}
          formatTime={formatTime}
          isLatest={false}
          isSpeakingNow={false}
        />
      )
    );
    expect(container.querySelector('[data-voice-tag]')).toBeNull();
    expect(container.querySelector('.lumen-transcript-turn-dot')).not.toBeNull();
  });

  it('keeps a numbered row untouched', () => {
    act(() =>
      root.render(
        <TranscriptSentenceRow
          sentence={sentence('s1', 'spk-1')}
          speakerName="Speaker 2"
          color={speakerColor('spk-1', ['spk-1'])}
          voiceTag="A"
          displayMs={0}
          formatTime={formatTime}
          isLatest={false}
          isSpeakingNow={false}
        />
      )
    );
    expect(container.querySelector('[data-voice-tag]')).toBeNull();
  });

  it('falls back to the previous chrome when no tag is supplied (playback rows)', () => {
    act(() =>
      root.render(
        <TranscriptSentenceRow
          sentence={sentence('s1', 'spk-1')}
          speakerName={UNKNOWN_SPEAKER_LABEL}
          color={speakerColor('spk-1', ['spk-1'])}
          order={['spk-1']}
          displayMs={0}
          formatTime={formatTime}
          isLatest={false}
          isSpeakingNow={false}
        />
      )
    );
    expect(container.querySelector('[data-voice-tag]')).toBeNull();
    // The initials avatar path is unchanged for every existing caller.
    expect(container.querySelector('.lumen-speaker-avatar')).not.toBeNull();
  });

  it('prefers the marker over the initials avatar, which collapses to "US"', () => {
    // The trap this ticket exists to avoid: `speakerInitials('Unknown speaker')`
    // is "US" for EVERY unnamed speaker, so switching the avatar on alone would
    // have drawn the same marker on both rows.
    act(() =>
      root.render(
        <TranscriptSentenceRow
          sentence={sentence('s1', 'spk-2')}
          speakerName={UNKNOWN_SPEAKER_LABEL}
          color={speakerColor('spk-2', [])}
          order={['spk-1', 'spk-2']}
          voiceTag="B"
          displayMs={0}
          formatTime={formatTime}
          isLatest={false}
          isSpeakingNow={false}
        />
      )
    );
    expect(container.querySelector('.lumen-speaker-avatar')).toBeNull();
    expect(container.querySelector('[data-voice-tag]')?.textContent).toBe('B');
    expect(container.textContent).not.toContain('US');
  });

  it('fits inside the existing meta-row height so Pulse rows do not grow', () => {
    const here = dirname(fileURLToPath(import.meta.url));
    const css = readFileSync(join(here, '../index.css'), 'utf8');
    const metaMinHeight = css.match(
      /\.lumen-transcript-turn-meta\s*\{[^}]*min-height:\s*([\d.]+)rem/
    )?.[1];
    const tagHeight = css.match(
      /\.lumen-transcript-voice-tag\s*\{[^}]*[^-]height:\s*([\d.]+)rem/
    )?.[1];
    expect(metaMinHeight).toBeDefined();
    expect(tagHeight).toBeDefined();
    expect(Number(tagHeight)).toBeLessThanOrEqual(Number(metaMinHeight));
  });
});
