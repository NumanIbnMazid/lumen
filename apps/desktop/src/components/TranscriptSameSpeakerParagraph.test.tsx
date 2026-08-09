// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { type Sentence, markSpeakerContinuations, speakerColor } from '../lib/transcript.js';
import { TranscriptSentenceRow } from './TranscriptSentenceRow.js';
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
  speakerCorrection?: TranscriptSpeakerCorrectionUi
) {
  const marked = markSpeakerContinuations(rows, identities);
  const order = rows.flatMap((row) => (row.speakerId ? [row.speakerId] : []));
  act(() => {
    root.render(
      marked.map((row) => (
        <TranscriptSentenceRow
          key={row.id}
          sentence={row}
          speakerName={
            row.speakerId ? (names.get(row.speakerId) ?? 'Unknown speaker') : 'Unknown speaker'
          }
          color={speakerColor(row.speakerId, order)}
          order={order}
          displayMs={row.startMs}
          formatTime={(ms) => `00:${String(ms / 1_000).padStart(2, '0')}`}
          isLatest={false}
          isSpeakingNow={false}
          {...(speakerCorrection ? { speakerCorrection } : {})}
        />
      ))
    );
  });
}

describe('same-speaker transcript paragraph', () => {
  it('shows one identity header for different cluster ids linked to one saved person', () => {
    const rows = [
      sentence('turn-a', 'cluster-a', 'First phrase.', 2_000),
      sentence('turn-b', 'cluster-b', 'The same person continues.', 5_000),
      sentence('turn-c', 'cluster-b', 'And continues again.', 9_000),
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

    expect(container.querySelectorAll('article')).toHaveLength(3);
    expect(container.querySelectorAll('.lumen-transcript-speaker-name')).toHaveLength(1);
    expect(container.querySelectorAll('.lumen-transcript-turn-colon')).toHaveLength(1);
    expect(container.querySelectorAll('.lumen-transcript-turn--continuation')).toHaveLength(2);
    expect(container.textContent?.match(/Known person/g)).toHaveLength(1);
    expect(container.textContent).toContain('First phrase.');
    expect(container.textContent).toContain('The same person continues.');
    expect(container.textContent).toContain('And continues again.');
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
    expect(container.querySelectorAll('.lumen-transcript-turn--continuation')).toHaveLength(0);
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
    expect(container.querySelectorAll('.lumen-transcript-turn--continuation')).toHaveLength(0);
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

    const continuation = container.querySelector('.lumen-transcript-turn--continuation');
    const correction = continuation?.querySelector<HTMLButtonElement>(
      '.lumen-transcript-continuation-speaker-action'
    );
    expect(correction?.getAttribute('aria-label')).toBe(
      'Known person. Change speaker for this line'
    );
    expect(correction?.style.opacity).toBe('1');
    act(() => correction?.click());
    expect(onOpen).toHaveBeenCalledTimes(1);
    expect(onOpen.mock.calls[0]?.[0]).toMatchObject({ id: 'turn-b', startMs: 5_000 });

    const corrected = continuation?.querySelector('.lumen-transcript-corrected-slot');
    expect(corrected?.getAttribute('data-visible')).toBe('true');
    expect(corrected?.getAttribute('aria-label')).toBe('Speaker auto-corrected');
    expect(container.querySelectorAll('.lumen-transcript-speaker-name')).toHaveLength(1);
  });
});
