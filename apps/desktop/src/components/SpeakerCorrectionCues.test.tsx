/**
 * LUM-0302 — the cues that make correcting a speaker one obvious step: an
 * unnamed chip says it can be named, and a line picker opened on a numbered
 * voice nobody has named yet starts with "every line" ticked.
 */
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

vi.mock('../hooks/useVoiceLibrary.js', () => ({
  useVoiceLibraryProfiles: () => [],
}));

/** A save the test can hold open, to stand in for a real round trip. */
let pendingSave: ((ok: boolean) => void) | null = null;
let holdSaves = false;

vi.mock('../lib/speakerAssignActions.js', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../lib/speakerAssignActions.js')>()),
  saveSpeakerDisplayName: vi.fn(() =>
    holdSaves
      ? new Promise<boolean>((resolve) => {
          pendingSave = resolve;
        })
      : Promise.resolve(true)
  ),
}));

import type { Speaker } from '../hooks/useSpeakers.js';
import { speakerColor } from '../lib/transcript.js';
import { SpeakerInlineChip } from './SpeakerInlineChip.js';
import { TranscriptSpeakerCorrectionPortal } from './TranscriptSpeakerAssignMenu.js';

function speaker(id: string, over: Partial<Speaker> = {}): Speaker {
  return {
    id,
    meeting_id: 'm1',
    label: id.toUpperCase(),
    name: null,
    voice_profile_id: null,
    ...over,
  } as Speaker;
}

const RECT = {
  top: 10,
  left: 10,
  bottom: 30,
  right: 110,
  width: 100,
  height: 20,
  x: 10,
  y: 10,
  toJSON: () => ({}),
} as DOMRect;

const SPEAKERS = [
  speaker('s1'),
  speaker('s2', { name: 'Rahim' }),
  speaker('s3', { match_source: 'provisional' }),
];
const ORDER = ['s1', 's2', 's3'];

let host: HTMLDivElement;
let root: Root;

beforeEach(() => {
  host = document.createElement('div');
  document.body.appendChild(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

function renderChip(subject: Speaker) {
  act(() => {
    root.render(
      <SpeakerInlineChip
        meetingId="m1"
        speaker={subject}
        speakerOrder={ORDER}
        color={speakerColor(subject.id, ORDER)}
        allSpeakers={SPEAKERS}
        voiceLibraryProfiles={[]}
      />
    );
  });
}

function renderLinePicker(
  currentSpeakerId: string | null,
  origin: 'line' | 'block' | 'slice' = 'line'
) {
  act(() => {
    root.render(
      <TranscriptSpeakerCorrectionPortal
        target={{
          sentenceId: 'turn-1',
          startMs: 5_000,
          endMs: 9_000,
          currentSpeakerId,
          anchorRect: RECT,
          scope: origin === 'block' ? 'block' : 'line',
          origin,
          lineCount: origin === 'block' ? 3 : 1,
        }}
        meetingId="m1"
        speakers={SPEAKERS}
        onClose={() => {}}
      />
    );
  });
}

function everyLineBox(): HTMLInputElement | null {
  return document.querySelector('input[type="checkbox"]');
}

describe('speaker correction cues (LUM-0302)', () => {
  it('marks an unnamed chip as something to name', () => {
    renderChip(SPEAKERS[0] as Speaker);
    const chip = host.querySelector<HTMLButtonElement>('.lumen-speaker-inline-chip-main');
    expect(chip?.getAttribute('aria-label')).toBe('Name Speaker 1');
    expect(chip?.querySelector('.lumen-speaker-inline-name-cue')).not.toBeNull();
  });

  it('describes an unnamed chip without repeating its name', () => {
    // A screen reader read "Name Speaker 1" twice: once as the name, once at the
    // start of the description (independent review, 2026-09-30).
    renderChip(SPEAKERS[0] as Speaker);
    const chip = host.querySelector<HTMLButtonElement>('.lumen-speaker-inline-chip-main');
    expect(chip?.title).not.toContain('Name Speaker 1');
    expect(chip?.title).toContain('type a name');
  });

  it('puts focus back on the chip when its rename field is closed with Escape', () => {
    renderChip(SPEAKERS[1] as Speaker);
    const chip = () => host.querySelector<HTMLButtonElement>('.lumen-speaker-inline-chip-main');
    act(() => chip()?.click());
    const field = host.querySelector<HTMLInputElement>('input');
    expect(document.activeElement).toBe(field);
    act(() => {
      field?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    });
    expect(chip()).not.toBeNull();
    expect(document.activeElement).toBe(chip());
  });

  it('leaves focus where the reader clicked after a name clash and a new name', async () => {
    // An Enter that hit a clash used to leave a flag behind, so the blur-save
    // after a click elsewhere pulled focus back to the chip (review, 2026-09-30).
    const outside = document.createElement('button');
    document.body.appendChild(outside);
    const people = [speaker('s2', { name: 'Rahim' }), speaker('s4', { name: 'Mina' })];
    act(() => {
      root.render(
        <SpeakerInlineChip
          meetingId="m1"
          speaker={people[0] as Speaker}
          speakerOrder={['s2', 's4']}
          color={speakerColor('s2', ['s2', 's4'])}
          allSpeakers={people}
          voiceLibraryProfiles={[]}
        />
      );
    });
    act(() => host.querySelector<HTMLButtonElement>('.lumen-speaker-inline-chip-main')?.click());
    const field = host.querySelector<HTMLInputElement>('input');
    const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
    const type = (text: string) =>
      act(() => {
        setValue?.call(field, text);
        field?.dispatchEvent(new Event('input', { bubbles: true }));
      });
    type('Mina');
    await act(async () => {
      field?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    });
    expect(host.textContent).toContain('merge “Mina”?');
    type('Mina Rahman');
    await act(async () => {
      outside.focus();
      field?.dispatchEvent(new FocusEvent('focusout', { bubbles: true }));
      for (let i = 0; i < 4; i++) await Promise.resolve();
    });
    expect(host.querySelector('input')).toBeNull();
    expect(document.activeElement).toBe(outside);
    outside.remove();
  });

  it('puts focus back on the chip after Enter saves a name, even when the save takes time', async () => {
    holdSaves = true;
    try {
      renderChip(SPEAKERS[1] as Speaker);
      const chip = () => host.querySelector<HTMLButtonElement>('.lumen-speaker-inline-chip-main');
      act(() => chip()?.click());
      const field = host.querySelector<HTMLInputElement>('input');
      const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
      act(() => {
        setValue?.call(field, 'Rahim Uddin');
        field?.dispatchEvent(new Event('input', { bubbles: true }));
      });
      await act(async () => {
        field?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
      });
      // A browser blurs a field when the save disables it.
      await act(async () => {
        field?.dispatchEvent(new FocusEvent('focusout', { bubbles: true }));
      });
      expect(host.querySelector('input')).not.toBeNull();
      await act(async () => {
        pendingSave?.(true);
        for (let i = 0; i < 4; i++) await Promise.resolve();
      });
      expect(host.querySelector('input')).toBeNull();
      expect(document.activeElement).toBe(chip());
    } finally {
      holdSaves = false;
      pendingSave = null;
    }
  });

  it('keeps Enter in the field from also pressing the chip it hands focus back to', () => {
    renderChip(SPEAKERS[1] as Speaker);
    act(() => host.querySelector<HTMLButtonElement>('.lumen-speaker-inline-chip-main')?.click());
    const field = host.querySelector<HTMLInputElement>('input');
    const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
    act(() => {
      setValue?.call(field, '');
      field?.dispatchEvent(new Event('input', { bubbles: true }));
    });
    const enter = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true });
    act(() => {
      field?.dispatchEvent(enter);
    });
    expect(enter.defaultPrevented).toBe(true);
    expect(host.querySelector('input')).toBeNull();
  });

  it('leaves a named chip as it was', () => {
    renderChip(SPEAKERS[1] as Speaker);
    const chip = host.querySelector<HTMLButtonElement>('.lumen-speaker-inline-chip-main');
    expect(chip?.hasAttribute('aria-label')).toBe(false);
    expect(chip?.querySelector('.lumen-speaker-inline-name-cue')).toBeNull();
  });

  it('ticks "every line" when the line belongs to a numbered voice with no name', () => {
    renderLinePicker('s1');
    expect(everyLineBox()?.checked).toBe(true);
  });

  // One render per test: a second render would reuse the first picker and never
  // read its starting state again (independent review, 2026-09-30).
  it('leaves "every line" unticked for a named speaker', () => {
    renderLinePicker('s2');
    expect(everyLineBox()?.checked).toBe(false);
  });

  it('leaves "every line" unticked for a provisional voice', () => {
    renderLinePicker('s3');
    expect(everyLineBox()?.checked).toBe(false);
  });

  it('leaves "every line" unticked when a paragraph header opened the picker', () => {
    // The header's own name promises its lines, not every line of the speaker.
    renderLinePicker('s1', 'block');
    expect(everyLineBox()?.checked).toBe(false);
  });

  it('leaves "every line" unticked when one slice of a line opened the picker', () => {
    // "Correct a part" exists to fix one piece of a line.
    renderLinePicker('s1', 'slice');
    expect(everyLineBox()?.checked).toBe(false);
  });
});
