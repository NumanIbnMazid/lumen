// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { type Sentence, speakerColor } from '../lib/transcript.js';
import { projectTranscriptParagraphs } from '../lib/transcriptParagraphs.js';
import { TranscriptParagraph } from './TranscriptParagraph.js';
import type { TranscriptSpeakerCorrectionUi } from './TranscriptSpeakerAssignMenu.js';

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

function sentence(id: string, speakerId: string | null, text: string, startMs: number): Sentence {
  return {
    id,
    speakerId,
    startMs,
    endMs: startMs + 2_000,
    text,
    speakerUpdatedAt: null,
    speakerUpdateReason: null,
    isComplete: true,
  };
}

function renderRows(
  rows: Sentence[],
  identities: ReadonlyMap<string, string>,
  names: ReadonlyMap<string, string>,
  speakerCorrection?: TranscriptSpeakerCorrectionUi,
  lineControls?: {
    onSeek: (sentence: Sentence) => void;
    onExportClip: (sentence: Sentence) => void;
  }
) {
  const paragraphs = projectTranscriptParagraphs(rows, identities);
  const order = Array.from(new Set(rows.flatMap((row) => (row.speakerId ? [row.speakerId] : []))));
  act(() => {
    root.render(
      paragraphs.map((paragraph) => (
        <TranscriptParagraph
          key={paragraph.key}
          paragraph={paragraph}
          getLineProps={({ sentence: row }) => ({
            sentence: row,
            speakerName: row.speakerId
              ? (names.get(row.speakerId) ?? 'Unknown speaker')
              : 'Unknown speaker',
            color: speakerColor(row.speakerId, order),
            order,
            displayMs: row.startMs,
            formatTime: (ms) => `00:${String(ms / 1_000).padStart(2, '0')}`,
            isLatest: false,
            isSpeakingNow: false,
            ...(speakerCorrection ? { speakerCorrection } : {}),
            ...(lineControls
              ? {
                  onSeek: () => lineControls.onSeek(row),
                  onExportClip: lineControls.onExportClip,
                }
              : {}),
          })}
        />
      ))
    );
  });
}

describe('same-speaker transcript paragraph', () => {
  it('renders seven adjacent canonical-owner turns as one accessible semantic paragraph', () => {
    const rows = Array.from({ length: 7 }, (_, index) =>
      sentence(
        `turn-${String(index + 1).padStart(32, '0')}`,
        index % 2 === 0 ? 'cluster-a' : 'cluster-b',
        `Stable line ${index + 1}.`,
        2_000 + index * 3_000
      )
    );
    const identities = new Map([
      ['cluster-a', 'profile:known-person'],
      ['cluster-b', 'profile:known-person'],
    ]);
    const names = new Map([
      ['cluster-a', 'Known person'],
      ['cluster-b', 'Known person'],
    ]);
    const onSeek = vi.fn();
    const onExportClip = vi.fn();

    renderRows(
      rows,
      identities,
      names,
      {
        openSentenceId: null,
        onOpen: vi.fn(),
      },
      { onSeek, onExportClip }
    );

    expect(container.querySelectorAll('article')).toHaveLength(1);
    expect(container.querySelectorAll('.lumen-transcript-semantic-paragraph')).toHaveLength(1);
    expect(container.querySelectorAll('.lumen-transcript-speaker-name')).toHaveLength(1);
    expect(container.querySelectorAll('.lumen-transcript-turn-colon')).toHaveLength(1);
    expect(container.querySelectorAll('[data-transcript-line-key]')).toHaveLength(7);
    const correctionTargets = Array.from(
      container.querySelectorAll<HTMLButtonElement>('button[aria-label*="Change speaker"]')
    );
    expect(correctionTargets).toHaveLength(7);
    expect(new Set(correctionTargets.map((target) => target.getAttribute('aria-label'))).size).toBe(
      7
    );
    const clipTargets = Array.from(
      container.querySelectorAll<HTMLButtonElement>('.lumen-transcript-paragraph-clip-action')
    );
    const timeTargets = Array.from(
      container.querySelectorAll<HTMLButtonElement>('.lumen-transcript-time--clickable')
    );
    expect(timeTargets).toHaveLength(7);
    expect(clipTargets).toHaveLength(7);
    expect(new Set(clipTargets.map((target) => target.getAttribute('aria-label'))).size).toBe(7);
    const lineFragments = Array.from(
      container.querySelectorAll<HTMLElement>('[data-transcript-line-key]')
    );
    for (const [index, fragment] of lineFragments.entries()) {
      const controls = Array.from(fragment.querySelectorAll<HTMLButtonElement>('button'));
      expect(controls).toHaveLength(3);
      expect(controls[0]?.classList.contains('lumen-transcript-time--clickable')).toBe(true);
      expect(controls[0]?.textContent).toBe(`00:${String(2 + index * 3).padStart(2, '0')}`);
      expect(controls[1]?.getAttribute('aria-label')).toBe(
        `Export audio clip for transcript line ${index + 1}`
      );
      expect(controls[2]?.dataset.transcriptLineCorrection).toBe(
        `turn-${String(index + 1).padStart(32, '0')}`
      );
      expect(
        controls.every((control) => !control.disabled && control.getAttribute('tabindex') !== '-1')
      ).toBe(true);
    }
    act(() => timeTargets[0]?.click());
    act(() => clipTargets[0]?.click());
    expect(onSeek).toHaveBeenCalledWith(rows[0]);
    expect(onExportClip).toHaveBeenCalledWith(rows[0]);
    expect(container.textContent?.match(/Known person/g)).toHaveLength(1);
    for (let index = 1; index <= 7; index += 1) {
      expect(container.textContent).toContain(`Stable line ${index}.`);
    }
  });

  it('reopens the header after an honestly unattributed interruption', () => {
    const rows = [
      sentence('turn-a', 'cluster-a', 'Before interruption.', 2_000),
      sentence('turn-unknown', null, 'Brief unattributed interruption.', 5_000),
      sentence('turn-b', 'cluster-b', 'Known person returns.', 7_000),
    ];
    const identities = new Map([
      ['cluster-a', 'profile:known-person'],
      ['cluster-b', 'profile:known-person'],
    ]);
    const names = new Map([
      ['cluster-a', 'Known person'],
      ['cluster-b', 'Known person'],
    ]);

    renderRows(rows, identities, names);

    const headers = Array.from(
      container.querySelectorAll('.lumen-transcript-speaker-name'),
      (element) => element.textContent
    );
    expect(headers).toEqual(['Known person', 'Unknown speaker', 'Known person']);
    expect(container.querySelectorAll('article')).toHaveLength(3);
    expect(container.querySelectorAll('.lumen-transcript-semantic-paragraph')).toHaveLength(3);
  });

  it('keeps different profiles separate when their display names happen to match', () => {
    const rows = [
      sentence('turn-a', 'cluster-a', 'First Alex.', 2_000),
      sentence('turn-b', 'cluster-b', 'Second Alex.', 5_000),
    ];
    const identities = new Map([
      ['cluster-a', 'profile:person-a'],
      ['cluster-b', 'profile:person-b'],
    ]);
    const names = new Map([
      ['cluster-a', 'Alex'],
      ['cluster-b', 'Alex'],
    ]);

    renderRows(rows, identities, names);

    expect(container.querySelectorAll('.lumen-transcript-speaker-name')).toHaveLength(2);
    expect(container.querySelectorAll('article')).toHaveLength(2);
  });

  it('keeps each continuation line correctable and exposes its own heal status', () => {
    const healed = sentence('turn-b', 'cluster-b', 'A healed continuation.', 5_000);
    healed.speakerUpdatedAt = 6_000;
    healed.speakerUpdateReason = 'local_first_relabel';
    const rows = [sentence('turn-a', 'cluster-a', 'Opening line.', 2_000), healed];
    const identities = new Map([
      ['cluster-a', 'profile:known-person'],
      ['cluster-b', 'profile:known-person'],
    ]);
    const names = new Map([
      ['cluster-a', 'Known person'],
      ['cluster-b', 'Known person'],
    ]);
    const onOpen = vi.fn();

    renderRows(rows, identities, names, { openSentenceId: null, onOpen });

    const continuation = container.querySelector('[data-transcript-line-key="turn-b"]');
    const correction = continuation?.querySelector<HTMLButtonElement>(
      '.lumen-transcript-continuation-speaker-action'
    );
    expect(correction?.getAttribute('aria-label')).toBe(
      'Known person. Change speaker for transcript line 2 at 00:05'
    );
    expect(correction?.style.opacity).toBe('1');
    act(() => correction?.click());
    expect(onOpen).toHaveBeenCalledTimes(1);
    expect(onOpen.mock.calls[0]?.[0]).toMatchObject({ id: 'turn-b', startMs: 5_000 });

    const corrected = continuation?.querySelector('.lumen-transcript-corrected-slot');
    expect(corrected?.getAttribute('data-visible')).toBe('true');
    expect(corrected?.getAttribute('aria-label')).toBe(
      'Speaker auto-corrected for transcript line 2'
    );
    expect(container.querySelectorAll('.lumen-transcript-speaker-name')).toHaveLength(1);
  });
});
