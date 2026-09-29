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

function renderLinePicker(currentSpeakerId: string | null) {
  act(() => {
    root.render(
      <TranscriptSpeakerCorrectionPortal
        target={{
          sentenceId: 'turn-1',
          startMs: 5_000,
          endMs: 9_000,
          currentSpeakerId,
          anchorRect: RECT,
          scope: 'line',
          lineCount: 1,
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

  it('leaves "every line" unticked for a named speaker or a provisional voice', () => {
    renderLinePicker('s2');
    expect(everyLineBox()?.checked).toBe(false);
    renderLinePicker('s3');
    expect(everyLineBox()?.checked).toBe(false);
  });
});
