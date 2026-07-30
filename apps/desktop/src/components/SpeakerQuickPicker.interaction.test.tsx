// @vitest-environment happy-dom
/**
 * LUM-0023 (owner-commissioned) — dispatch regression tests for the speaker
 * quick picker, the manual-correction decision point. Pins:
 *  - exact action-layer dispatch per scope (cluster vs line) and per target,
 *  - the SC2 merge-confirm (a colliding rename must ask, never silently merge
 *    two voice identities),
 *  - the LUM-0101 double-dispatch latch (a hard double-click must produce ONE
 *    correction IPC, else a duplicate speaker can be created for the range),
 *  - failure keeps the picker open (no silent loss of the user's intent).
 */
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const calls: Array<{ fn: string; args: unknown[] }> = [];
let nextResult: Promise<boolean> | boolean = true;

vi.mock('../lib/speakerAssignActions.js', async (importOriginal) => {
  const original = await importOriginal<typeof import('../lib/speakerAssignActions.js')>();
  return {
    ...original,
    applyClusterAssignTarget: vi.fn((...args: unknown[]) => {
      calls.push({ fn: 'applyClusterAssignTarget', args });
      return Promise.resolve(nextResult);
    }),
    applyLineAssignTarget: vi.fn((...args: unknown[]) => {
      calls.push({ fn: 'applyLineAssignTarget', args });
      return Promise.resolve(nextResult);
    }),
    saveSpeakerDisplayName: vi.fn((...args: unknown[]) => {
      calls.push({ fn: 'saveSpeakerDisplayName', args });
      return Promise.resolve(nextResult);
    }),
  };
});

import type { Speaker } from '../hooks/useSpeakers.js';
import { SPEAKER_PICKER_ANNOUNCER_ID, SpeakerQuickPicker } from './SpeakerQuickPicker.js';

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

let host: HTMLDivElement;
let root: Root | null = null;
let closed = 0;
let assigned = 0;

function renderCluster(over: Record<string, unknown> = {}) {
  root = createRoot(host);
  act(() => {
    root?.render(
      <SpeakerQuickPicker
        scope="cluster"
        meetingId="m1"
        fromSpeakerId="s1"
        anchorRect={RECT}
        speakers={[speaker('s1'), speaker('s2', { name: 'Rahim' })]}
        voiceLibraryProfiles={[
          { id: 'vp1', name: 'Mina' },
          { id: 'vp2', name: 'Linked Voice' },
        ]}
        onClose={() => {
          closed += 1;
        }}
        onAssigned={() => {
          assigned += 1;
        }}
        {...over}
      />
    );
  });
}

function renderLine() {
  root = createRoot(host);
  act(() => {
    root?.render(
      <SpeakerQuickPicker
        scope="line"
        meetingId="m1"
        startMs={5_000}
        endMs={9_000}
        currentSpeakerId="s1"
        anchorRect={RECT}
        speakers={[speaker('s1'), speaker('s2', { name: 'Rahim' })]}
        voiceLibraryProfiles={[{ id: 'vp1', name: 'Mina' }]}
        onClose={() => {
          closed += 1;
        }}
      />
    );
  });
}

function menuItems(): HTMLButtonElement[] {
  return Array.from(document.querySelectorAll('button[role="menuitem"]')) as HTMLButtonElement[];
}

function itemByLabel(label: string): HTMLButtonElement | undefined {
  return menuItems().find((b) => b.textContent?.includes(label));
}

async function click(el: Element | null | undefined) {
  if (!el) throw new Error('element not found');
  await act(async () => {
    (el as HTMLElement).click();
    for (let i = 0; i < 8; i++) await Promise.resolve();
  });
}

async function typeAndEnter(text: string) {
  const input = document.querySelector('input') as HTMLInputElement | null;
  if (!input) throw new Error('input not found');
  // Controlled input: React's value tracker ignores a plain `.value =` write,
  // so go through the native setter before dispatching the input event.
  const setValue = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(input), 'value')?.set;
  await act(async () => {
    setValue?.call(input, text);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await act(async () => {
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    for (let i = 0; i < 8; i++) await Promise.resolve();
  });
}

beforeEach(() => {
  host = document.createElement('div');
  document.body.appendChild(host);
  calls.length = 0;
  nextResult = true;
  closed = 0;
  assigned = 0;
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  host.remove();
  document.body.innerHTML = '';
});

describe('SpeakerQuickPicker dispatch', () => {
  it('cluster: picking a meeting speaker dispatches exactly that reassignment and closes', async () => {
    renderCluster();
    await click(itemByLabel('Rahim'));
    expect(calls).toEqual([
      {
        fn: 'applyClusterAssignTarget',
        args: ['m1', 's1', { kind: 'meeting_speaker', speakerId: 's2' }],
      },
    ]);
    expect(assigned).toBe(1);
    expect(closed).toBe(1);
  });

  it('cluster: picking a voice-library profile dispatches the voice_profile target', async () => {
    renderCluster();
    await click(itemByLabel('Mina'));
    expect(calls).toEqual([
      {
        fn: 'applyClusterAssignTarget',
        args: ['m1', 's1', { kind: 'voice_profile', voiceProfileId: 'vp1' }],
      },
    ]);
  });

  it('line: picking a speaker dispatches the line range, not the cluster', async () => {
    renderLine();
    await click(itemByLabel('Rahim'));
    expect(calls).toEqual([
      {
        fn: 'applyLineAssignTarget',
        args: ['m1', 5_000, 9_000, { kind: 'meeting_speaker', speakerId: 's2' }],
      },
    ]);
    expect(closed).toBe(1);
  });

  it('line: typing a new name dispatches a new_name correction for the range', async () => {
    renderLine();
    await typeAndEnter('Karim');
    expect(calls).toEqual([
      {
        fn: 'applyLineAssignTarget',
        args: ['m1', 5_000, 9_000, { kind: 'new_name', displayName: 'Karim' }],
      },
    ]);
  });

  it('cluster rename without collision saves the display name', async () => {
    renderCluster();
    await typeAndEnter('Brand New Person');
    expect(calls).toEqual([
      { fn: 'saveSpeakerDisplayName', args: ['s1', 'Brand New Person', 'm1'] },
    ]);
  });

  it('SC2: a rename colliding with an existing identity asks before merging', async () => {
    renderCluster();
    await typeAndEnter('Rahim');
    // No dispatch yet — the merge confirm must be shown instead.
    expect(calls).toEqual([]);
    expect(document.body.textContent).toContain('Rahim');
    const confirm = Array.from(document.querySelectorAll('button')).find((b) =>
      /merge/i.test(b.textContent ?? '')
    );
    expect(confirm).toBeTruthy();
    await click(confirm);
    expect(calls).toEqual([{ fn: 'saveSpeakerDisplayName', args: ['s1', 'Rahim', 'm1'] }]);
  });

  it('LUM-0101 latch: a hard double-click dispatches exactly one correction', async () => {
    renderCluster();
    const target = itemByLabel('Rahim');
    if (!target) throw new Error('option not found');
    await act(async () => {
      target.click();
      target.click(); // second click before React re-renders with disabled=true
      for (let i = 0; i < 8; i++) await Promise.resolve();
    });
    expect(calls).toHaveLength(1);
  });

  it('a failed dispatch keeps the picker open for retry', async () => {
    nextResult = false;
    renderCluster();
    await click(itemByLabel('Rahim'));
    expect(closed).toBe(0);
    expect(assigned).toBe(0);
    // Latch released — a retry dispatches again.
    await click(itemByLabel('Rahim'));
    expect(calls).toHaveLength(2);
  });

  it('excludes the source speaker and already-linked profiles from the options', () => {
    renderCluster({
      speakers: [speaker('s1'), speaker('s2', { name: 'Rahim', voice_profile_id: 'vp2' })],
    });
    const labels = menuItems().map((b) => b.textContent ?? '');
    // s1 (the source cluster) is not offered as a target.
    expect(labels.some((l) => l.includes('Speaker 1'))).toBe(false);
    // vp2 is linked to s2 → deduplicated out of the library section.
    expect(labels.some((l) => l.includes('Linked Voice'))).toBe(false);
    expect(labels.some((l) => l.includes('Mina'))).toBe(true);
  });
});

/**
 * W28 F7 (session 7 → W30 fix pass) — three compounding a11y defects in the
 * moat feature's correction popover: Escape was swallowed, focus was never
 * restored, and success was never announced. All three regression-guarded here.
 */
describe('SpeakerQuickPicker accessibility (LUM-0164 / W28 F7)', () => {
  it('Escape closes the picker instead of being trapped (WCAG 2.1.2)', async () => {
    renderCluster();
    const input = document.querySelector('input');
    if (!input) throw new Error('input not found');
    await act(async () => {
      input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    });
    expect(closed).toBe(1);
    // Dismissing must not itself dispatch a correction.
    expect(calls).toEqual([]);
  });

  it('restores focus to the invoking trigger once the picker unmounts after a successful pick (WCAG 2.4.3)', async () => {
    const trigger = document.createElement('button');
    trigger.textContent = 'reassign';
    document.body.appendChild(trigger);
    trigger.focus();
    expect(document.activeElement).toBe(trigger);

    renderCluster();
    // Mount steals focus into the picker's own input — the pre-fix baseline
    // ("every correction dumps the user at <body>") starts from here.
    expect(document.activeElement).not.toBe(trigger);

    await click(itemByLabel('Rahim'));
    expect(closed).toBe(1);
    // `onClose` only asks the parent to stop rendering us — a real consumer
    // (e.g. SpeakerInlineChip) responds by unmounting; mirror that here.
    act(() => root?.unmount());
    root = null;

    expect(document.activeElement).toBe(trigger);
    trigger.remove();
  });

  it('restores focus to the invoking trigger when dismissed via Escape without picking anything', async () => {
    const trigger = document.createElement('button');
    trigger.textContent = 'reassign';
    document.body.appendChild(trigger);
    trigger.focus();

    renderCluster();
    const input = document.querySelector('input');
    if (!input) throw new Error('input not found');
    await act(async () => {
      input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    });
    expect(closed).toBe(1);
    act(() => root?.unmount());
    root = null;

    expect(document.activeElement).toBe(trigger);
    trigger.remove();
  });

  it('does not attempt to focus a trigger that has since been removed (e.g. a virtualized row)', async () => {
    const trigger = document.createElement('button');
    document.body.appendChild(trigger);
    trigger.focus();
    const focusSpy = vi.spyOn(trigger, 'focus');

    renderCluster();
    await click(itemByLabel('Rahim'));
    trigger.remove(); // simulate the transcript virtualizing the row away
    focusSpy.mockClear();
    act(() => root?.unmount());
    root = null;

    expect(focusSpy).not.toHaveBeenCalled();
  });

  it('announces a successful correction to screen readers (WCAG 4.1.3)', async () => {
    renderCluster();
    await click(itemByLabel('Rahim'));
    const region = document.getElementById(SPEAKER_PICKER_ANNOUNCER_ID);
    expect(region).not.toBeNull();
    expect(region?.tagName.toLowerCase()).toBe('output');
    expect(region?.getAttribute('aria-live')).toBe('polite');
    expect(region?.textContent).toBe('Speaker corrected.');
  });

  it('does NOT announce anything when dismissed without a correction (no flooding — W28 P4)', async () => {
    renderCluster();
    const input = document.querySelector('input');
    if (!input) throw new Error('input not found');
    await act(async () => {
      input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    });
    expect(document.getElementById(SPEAKER_PICKER_ANNOUNCER_ID)).toBeNull();
  });

  it('does NOT announce anything on a failed dispatch (picker stays open for retry)', async () => {
    nextResult = false;
    renderCluster();
    await click(itemByLabel('Rahim'));
    expect(closed).toBe(0);
    expect(document.getElementById(SPEAKER_PICKER_ANNOUNCER_ID)).toBeNull();
  });
});
