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

function renderLine(
  over: {
    currentSpeakerId?: string | null;
    speakers?: Speaker[];
    lineCount?: number;
    restrictToOwner?: boolean;
    profiles?: Array<{ id: string; name: string }>;
    initialApplyToWholeSpeaker?: boolean;
  } = {}
) {
  root = createRoot(host);
  act(() => {
    root?.render(
      <SpeakerQuickPicker
        scope="line"
        meetingId="m1"
        startMs={5_000}
        endMs={9_000}
        currentSpeakerId={'currentSpeakerId' in over ? (over.currentSpeakerId ?? null) : 's1'}
        anchorRect={RECT}
        speakers={over.speakers ?? [speaker('s1'), speaker('s2', { name: 'Rahim' })]}
        voiceLibraryProfiles={over.profiles ?? [{ id: 'vp1', name: 'Mina' }]}
        {...(over.lineCount !== undefined ? { lineCount: over.lineCount } : {})}
        {...(over.initialApplyToWholeSpeaker !== undefined
          ? { initialApplyToWholeSpeaker: over.initialApplyToWholeSpeaker }
          : {})}
        {...(over.restrictToOwner !== undefined ? { restrictToOwner: over.restrictToOwner } : {})}
        onClose={() => {
          closed += 1;
        }}
      />
    );
  });
}

/** Opened from a paragraph header: the whole block's span, and its row count. */
function renderBlock(over: { currentSpeakerId?: string | null; lineCount?: number } = {}) {
  renderLine({
    ...over,
    lineCount: over.lineCount ?? 3,
    restrictToOwner: true,
  });
}

function menuItems(): HTMLButtonElement[] {
  return Array.from(document.querySelectorAll('button[role="menuitem"]')) as HTMLButtonElement[];
}

function itemByLabel(label: string): HTMLButtonElement | undefined {
  return menuItems().find((b) => b.textContent?.includes(label));
}

function wholeSpeakerCheckbox(): HTMLInputElement | null {
  return document.querySelector('input[type="checkbox"]');
}

async function toggleWholeSpeaker() {
  const box = wholeSpeakerCheckbox();
  if (!box) throw new Error('whole-speaker checkbox not found');
  await act(async () => {
    box.click();
    for (let i = 0; i < 8; i++) await Promise.resolve();
  });
}

function saveButton(): HTMLButtonElement | undefined {
  return Array.from(document.querySelectorAll('button')).find(
    (b) => b.getAttribute('aria-label') === 'Save name'
  );
}

function alertBanner(): HTMLElement | null {
  return document.querySelector('[role="alert"]');
}

/** The affirmative button inside whichever confirmation banner is showing. */
function confirmButton(pattern: RegExp): HTMLButtonElement | undefined {
  return Array.from(alertBanner()?.querySelectorAll('button') ?? []).find((b) =>
    pattern.test(b.textContent ?? '')
  );
}

async function click(el: Element | null | undefined) {
  if (!el) throw new Error('element not found');
  await act(async () => {
    (el as HTMLElement).click();
    for (let i = 0; i < 8; i++) await Promise.resolve();
  });
}

async function type(text: string) {
  const input = document.querySelector('input') as HTMLInputElement | null;
  if (!input) throw new Error('input not found');
  // Controlled input: React's value tracker ignores a plain `.value =` write,
  // so go through the native setter before dispatching the input event.
  const setValue = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(input), 'value')?.set;
  await act(async () => {
    setValue?.call(input, text);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  return input;
}

async function typeAndEnter(text: string) {
  const input = await type(text);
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
        // A one-row span passes no owner restriction: its half-open bounds
        // already spare the touching neighbours, and restricting it would
        // change behaviour that shipped with no defect to point at.
        args: ['m1', 5_000, 9_000, { kind: 'meeting_speaker', speakerId: 's2' }, undefined],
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
        args: ['m1', 5_000, 9_000, { kind: 'new_name', displayName: 'Karim' }, undefined],
      },
    ]);
  });

  it('offers Save once a name is typed, and Save does what Enter does', async () => {
    renderLine();
    expect(saveButton()).toBeUndefined();
    await type('   ');
    expect(saveButton()).toBeUndefined();
    await type('Karim');
    await click(saveButton());
    expect(calls).toEqual([
      {
        fn: 'applyLineAssignTarget',
        args: ['m1', 5_000, 9_000, { kind: 'new_name', displayName: 'Karim' }, undefined],
      },
    ]);
  });

  it('still asks before Save renames every line of a named speaker', async () => {
    renderLine({
      currentSpeakerId: 's3',
      speakers: [speaker('s1'), speaker('s2', { name: 'Rahim' }), speaker('s3', { name: 'Kamal' })],
    });
    await toggleWholeSpeaker();
    await type('Brand New Person');
    await click(saveButton());
    expect(calls).toEqual([]);
    expect(alertBanner()?.textContent).toContain('Brand New Person');
  });

  it('Save names an unnamed speaker on every line in one step, as Enter does', async () => {
    renderLine();
    await toggleWholeSpeaker();
    await type('Brand New Person');
    await click(saveButton());
    expect(alertBanner()).toBeNull();
    expect(calls).toEqual([
      { fn: 'saveSpeakerDisplayName', args: ['s1', 'Brand New Person', 'm1'] },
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

  // Correcting one line at a time was all this picker could do, so a speaker
  // the engine mislabelled had to be fixed row by row down the whole meeting
  // (owner report, 2026-08-12). The bulk action already existed in the speaker
  // panel; what was missing was reaching it from the transcript.
  it('moves only the one line by default', async () => {
    renderLine();
    expect(wholeSpeakerCheckbox()).not.toBeNull();
    expect(wholeSpeakerCheckbox()?.checked).toBe(false);
    await click(itemByLabel('Rahim'));
    expect(calls.map((c) => c.fn)).toEqual(['applyLineAssignTarget']);
  });

  // LUM-0302: naming a numbered voice nobody has named yet almost always means all of their
  // lines, so the transcript opens the picker with that ticked; picking a person still asks.
  it('can open with every line of the speaker selected, and still asks before moving them', async () => {
    renderLine({ initialApplyToWholeSpeaker: true });
    expect(wholeSpeakerCheckbox()?.checked).toBe(true);
    await click(itemByLabel('Rahim'));
    expect(calls).toEqual([]);
    expect(alertBanner()?.textContent).toContain('every line from');
  });

  it('lists a library profile named like a speaker in this meeting only once', () => {
    renderLine({
      profiles: [
        { id: 'vp1', name: 'Mina' },
        { id: 'vp2', name: 'rahim ' },
      ],
    });
    const labels = menuItems().map((item) => item.textContent?.trim().toLowerCase());
    expect(labels.filter((label) => label === 'rahim')).toHaveLength(1);
    expect(labels).toContain('mina');
  });

  it('scrolls the suggestions in a box that is not the fieldset', () => {
    // A fieldset does not clip its own overflow, so the last names were drawn under
    // "Mark unidentified". The scrolling box is a div around it.
    renderLine();
    const group = document.querySelector('fieldset[aria-label="Suggested speakers"]');
    expect(group?.classList.contains('lumen-speaker-quick-options')).toBe(false);
    expect(group?.parentElement?.classList.contains('lumen-speaker-quick-options')).toBe(true);
  });

  it('moves every line of the speaker when asked to, once confirmed', async () => {
    renderLine();
    await toggleWholeSpeaker();
    await click(itemByLabel('Rahim'));
    await click(confirmButton(/move every line/i));
    expect(calls).toHaveLength(1);
    expect(calls[0]?.fn).toBe('applyClusterAssignTarget');
    // The speaker the line currently wears, not the line's own span.
    expect(calls[0]?.args.slice(0, 2)).toEqual(['m1', 's1']);
  });

  // `applyClusterAssignTarget` has no `new_name` case and returns false for
  // one, so routing a typed name through it would silently do nothing.
  // Renaming the whole speaker is `speaker_rename`, not a line correction.
  // LUM-0306 (the owner's decision): a speaker nobody has named yet is named on
  // every line at once, as from their chip, and the change is announced.
  it('names an unnamed speaker on every line at once when a new name is typed', async () => {
    renderLine();
    await toggleWholeSpeaker();
    await typeAndEnter('Priya');
    expect(alertBanner()).toBeNull();
    expect(calls).toEqual([{ fn: 'saveSpeakerDisplayName', args: ['s1', 'Priya', 'm1'] }]);
    expect(document.getElementById(SPEAKER_PICKER_ANNOUNCER_ID)?.textContent).toBe(
      'Speaker corrected on every line from Speaker 1.'
    );
  });

  // LUM-0101 SC2: `speaker_rename` resolves through `upsert_voice_profile_by_name`,
  // which MERGES two voice identities across the whole library. Cluster scope has
  // always confirmed first; the bulk-from-a-line route reached the same call with
  // no gate at all, found by independent review.
  it('confirms before a bulk rename merges two existing voice identities', async () => {
    renderLine();
    await toggleWholeSpeaker();
    await typeAndEnter('Rahim');
    expect(calls).toEqual([]);
    expect(alertBanner()?.textContent).toContain('Rahim');
  });

  // Independent review, 2026-08-13: the bulk confirmation covered only the
  // option-picking half. Typing a brand-new name with the box ticked renamed the
  // whole speaker outright, with no confirmation of any kind. A speaker who
  // already has a name still gets that confirmation (LUM-0306 exempts only an
  // unnamed one).
  const named = () => [
    speaker('s1'),
    speaker('s2', { name: 'Rahim' }),
    speaker('s3', { name: 'Kamal' }),
  ];

  it('asks before a typed name renames every line of a named speaker', async () => {
    renderLine({ currentSpeakerId: 's3', speakers: named() });
    await toggleWholeSpeaker();
    await typeAndEnter('Brand New Person');
    expect(calls).toEqual([]);
    const banner = document.querySelector('[role="alert"]');
    expect(banner?.textContent).toContain('every line from');
    expect(banner?.textContent).toContain('Brand New Person');
  });

  it('renames the named speaker once that confirmation is accepted', async () => {
    renderLine({ currentSpeakerId: 's3', speakers: named() });
    await toggleWholeSpeaker();
    await typeAndEnter('Brand New Person');
    const confirm = Array.from(document.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('Move every line')
    );
    await click(confirm);
    expect(calls).toEqual([
      { fn: 'saveSpeakerDisplayName', args: ['s3', 'Brand New Person', 'm1'] },
    ]);
  });

  it('still asks before a typed name renames every line of a provisional voice', async () => {
    renderLine({
      currentSpeakerId: 's4',
      speakers: [
        speaker('s1'),
        speaker('s2', { name: 'Rahim' }),
        speaker('s4', { match_source: 'provisional' } as Partial<Speaker>),
      ],
    });
    await toggleWholeSpeaker();
    await typeAndEnter('Brand New Person');
    expect(calls).toEqual([]);
    expect(alertBanner()?.textContent).toContain('Brand New Person');
  });

  it('names an unnamed speaker on only this line when the box is unticked', async () => {
    renderLine({ initialApplyToWholeSpeaker: true });
    await toggleWholeSpeaker();
    await typeAndEnter('Priya');
    expect(alertBanner()).toBeNull();
    expect(calls.map((c) => c.fn)).toEqual(['applyLineAssignTarget']);
  });

  it('does not offer the bulk action on a line nobody is named on', async () => {
    renderLine({ currentSpeakerId: null });
    expect(wholeSpeakerCheckbox()).toBeNull();
  });
});

/**
 * RC6 — the bulk control shipped without a confirmation, without an outcome
 * announcement of its own, and with an unexamined availability rule. One
 * mis-tick rewrote every line of a speaker with no undo and no signal.
 */
describe('SpeakerQuickPicker bulk speaker change (audit RC6)', () => {
  it('asks before moving every line, naming both the speaker and the destination', async () => {
    renderLine();
    await toggleWholeSpeaker();
    await click(itemByLabel('Rahim'));
    // Nothing dispatched yet — the reader has to agree first.
    expect(calls).toEqual([]);
    const banner = alertBanner();
    expect(banner?.textContent).toContain('Speaker 1');
    expect(banner?.textContent).toContain('Rahim');
    await click(confirmButton(/move every line/i));
    expect(calls).toEqual([
      {
        fn: 'applyClusterAssignTarget',
        args: ['m1', 's1', { kind: 'meeting_speaker', speakerId: 's2' }],
      },
    ]);
  });

  it('cancelling the bulk confirmation dispatches nothing and keeps the picker open', async () => {
    renderLine();
    await toggleWholeSpeaker();
    await click(itemByLabel('Rahim'));
    await click(confirmButton(/^cancel$/i));
    expect(calls).toEqual([]);
    expect(closed).toBe(0);
    expect(alertBanner()).toBeNull();
    // The checkbox is still ticked, so a deliberate retry still bulk-moves.
    expect(wholeSpeakerCheckbox()?.checked).toBe(true);
  });

  it('confirms a bulk move onto a voice-library profile too', async () => {
    renderLine();
    await toggleWholeSpeaker();
    await click(itemByLabel('Mina'));
    expect(calls).toEqual([]);
    await click(confirmButton(/move every line/i));
    expect(calls).toEqual([
      {
        fn: 'applyClusterAssignTarget',
        args: ['m1', 's1', { kind: 'voice_profile', voiceProfileId: 'vp1' }],
      },
    ]);
  });

  // Rule: the new confirmation must not stand in for the SC2 collision gate,
  // which guards a different and worse outcome (two voice identities merged
  // across the whole library, not just this meeting's lines).
  it('keeps the SC2 collision gate on the bulk rename path, then merges on confirm', async () => {
    renderLine();
    await toggleWholeSpeaker();
    await typeAndEnter('Rahim');
    expect(calls).toEqual([]);
    expect(alertBanner()?.textContent).toContain('voice prints merge');
    await click(confirmButton(/merge with rahim/i));
    expect(calls).toEqual([{ fn: 'saveSpeakerDisplayName', args: ['s1', 'Rahim', 'm1'] }]);
  });

  // Both banners are `role="alert"` and both commit a bulk change; showing two
  // at once would leave a reader confirming one and committing the other.
  it('never shows the merge confirmation and the bulk confirmation together', async () => {
    renderLine();
    await toggleWholeSpeaker();
    await typeAndEnter('Rahim');
    expect(document.querySelectorAll('[role="alert"]')).toHaveLength(1);
    await click(itemByLabel('Mina'));
    expect(document.querySelectorAll('[role="alert"]')).toHaveLength(1);
    expect(alertBanner()?.textContent).not.toContain('voice prints merge');
    expect(calls).toEqual([]);
  });

  // The pending confirm was raised for a scope the checkbox defines. Untick it
  // and `renameTargetId` becomes null, so committing would silently do nothing.
  it('drops a pending confirmation when the bulk checkbox is unticked', async () => {
    renderLine();
    await toggleWholeSpeaker();
    await typeAndEnter('Rahim');
    expect(alertBanner()).not.toBeNull();
    await toggleWholeSpeaker();
    expect(alertBanner()).toBeNull();
    expect(calls).toEqual([]);
  });

  // A confirmation still on screen after the reader started typing a different
  // answer would commit the option they walked away from.
  it('drops a pending bulk confirmation once the reader starts typing a name instead', async () => {
    renderLine();
    await toggleWholeSpeaker();
    await click(itemByLabel('Rahim'));
    expect(alertBanner()).not.toBeNull();
    await type('Kar');
    expect(alertBanner()).toBeNull();
    expect(calls).toEqual([]);
  });

  it('announces a bulk change as a distinct outcome from a one-line change (WCAG 4.1.3)', async () => {
    renderLine();
    await toggleWholeSpeaker();
    await click(itemByLabel('Rahim'));
    await click(confirmButton(/move every line/i));
    const region = document.getElementById(SPEAKER_PICKER_ANNOUNCER_ID);
    expect(region?.getAttribute('aria-live')).toBe('polite');
    expect(region?.textContent).not.toBe('Speaker corrected.');
    expect(region?.textContent).toContain('every line');
    expect(region?.textContent).toContain('Speaker 1');
  });

  it('still announces the one-line outcome when only this line moved', async () => {
    renderLine();
    await click(itemByLabel('Rahim'));
    expect(document.getElementById(SPEAKER_PICKER_ANNOUNCER_ID)?.textContent).toBe(
      'Speaker corrected.'
    );
  });

  /**
   * Availability (RC6 #1). A row shows no name for three different reasons
   * (`SpeakerIdentityGap`), and only ONE of them is a true `null` speaker id.
   * A row whose voice is merely unpromoted or unnumbered still carries a
   * cluster, which is exactly what `applyClusterAssignTarget` needs — so the
   * bulk action is available on the "Unknown speaker" rows a reader most wants
   * it on.
   */
  it('offers the bulk action on an Unknown speaker row whose cluster is only unpromoted', async () => {
    renderLine({
      currentSpeakerId: 's1',
      speakers: [speaker('s1', { match_source: 'provisional' }), speaker('s2', { name: 'Rahim' })],
    });
    expect(wholeSpeakerCheckbox()).not.toBeNull();
    await toggleWholeSpeaker();
    await click(itemByLabel('Rahim'));
    await click(confirmButton(/move every line/i));
    expect(calls).toEqual([
      {
        fn: 'applyClusterAssignTarget',
        args: ['m1', 's1', { kind: 'meeting_speaker', speakerId: 's2' }],
      },
    ]);
  });

  it('offers the bulk action for a cluster the speaker projection has not caught up with', async () => {
    renderLine({ currentSpeakerId: 'acoustic-only' });
    expect(wholeSpeakerCheckbox()).not.toBeNull();
    await toggleWholeSpeaker();
    await click(itemByLabel('Rahim'));
    await click(confirmButton(/move every line/i));
    expect(calls[0]?.args.slice(0, 2)).toEqual(['m1', 'acoustic-only']);
  });

  /**
   * `applyClusterAssignTarget` returns false for a `reset` target — there is no
   * bulk "mark unidentified" behind it. Routing the reset there while the
   * checkbox was ticked failed silently: no change, no error, picker open.
   */
  it('marks only this line unidentified while the bulk checkbox is ticked, and says so', async () => {
    renderLine();
    await toggleWholeSpeaker();
    const reset = itemByLabel('unidentified');
    expect(reset?.textContent).toContain('this line');
    await click(reset);
    expect(calls).toEqual([
      { fn: 'applyLineAssignTarget', args: ['m1', 5_000, 9_000, { kind: 'reset' }, undefined] },
    ]);
  });

  /**
   * Finding 5: the speaker name at the top of a block was inert, so a reader
   * who wanted the whole block moved had to correct it one row at a time.
   * Opened from there, the picker speaks for the block and the correction is
   * confined to the block's owner.
   */
  it('block: names the number of lines it will move', () => {
    renderBlock({ lineCount: 4 });
    const menu = document.querySelector('[role="menu"]');
    expect(menu?.getAttribute('aria-label')).toBe('Who spoke these 4 lines?');
  });

  it('block: a single-line block still speaks in the singular', () => {
    renderBlock({ lineCount: 1 });
    const menu = document.querySelector('[role="menu"]');
    expect(menu?.getAttribute('aria-label')).toBe('Who spoke this line?');
  });

  it('block: picking a speaker moves the span but only its current owner', async () => {
    renderBlock();
    await click(itemByLabel('Rahim'));
    expect(calls).toEqual([
      {
        fn: 'applyLineAssignTarget',
        args: [
          'm1',
          5_000,
          9_000,
          { kind: 'meeting_speaker', speakerId: 's2' },
          { currentOwnerId: 's1' },
        ],
      },
    ]);
  });

  it('block: an unattributed block restricts to the rows nobody owns', async () => {
    renderBlock({ currentSpeakerId: null });
    await click(itemByLabel('Rahim'));
    expect(calls).toEqual([
      {
        fn: 'applyLineAssignTarget',
        args: [
          'm1',
          5_000,
          9_000,
          { kind: 'meeting_speaker', speakerId: 's2' },
          { currentOwnerId: null },
        ],
      },
    ]);
  });

  it('block: the unidentify action says it covers the block, not one line', () => {
    renderBlock({ lineCount: 3 });
    expect(itemByLabel('unidentified')?.textContent).toContain('these lines');
  });
});
