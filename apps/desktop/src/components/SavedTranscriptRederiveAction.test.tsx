// @vitest-environment happy-dom
import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Sentence } from '../lib/transcript.js';

/**
 * LUM-0224 option A — the control that replaces the option-B sentence.
 *
 * The sentence said "Lumen does not listen to this recording again". That stops
 * being true the moment this control exists, so the sentence is gone and these
 * tests pin what took its place: the action itself, the plain reason when it
 * cannot run, and the three different endings a run can have.
 *
 * Unit tier. These assert the rendered DOM against a scripted backend; they are
 * not evidence that a real re-derivation of a real meeting behaves this way.
 */

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

/** Resolved from THIS file so the run directory cannot change the result. */
const INDEX_CSS = readFileSync(
  resolve(dirname(fileURLToPath(import.meta.url)), '../index.css'),
  'utf8'
);

type StatusPayload = {
  meetingId: string;
  canRederive: boolean;
  blockedCode?: string;
  blockedMessage?: string;
  segmentCount: number;
  protectedCount: number;
  inFlight: boolean;
};

const state = vi.hoisted(() => ({
  status: null as unknown,
  statusError: null as unknown,
  startError: null as unknown,
  calls: [] as { command: string; args: unknown }[],
  sentences: [] as Sentence[],
}));

/**
 * One event, several listeners. A single-slot mock would keep only the last
 * subscriber and make an assertion pass for the wrong reason.
 */
const handlers = vi.hoisted(() => new Map<string, Set<(event: { payload: unknown }) => void>>());

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((command: string, args: unknown) => {
    state.calls.push({ command, args });
    if (command === 'rederive_speakers_status') {
      return state.statusError ? Promise.reject(state.statusError) : Promise.resolve(state.status);
    }
    if (command === 'rederive_speakers') {
      return state.startError
        ? Promise.reject(state.startError)
        : Promise.resolve({ meetingId: 'm1', segmentCount: 40, protectedCount: 0 });
    }
    return Promise.resolve(undefined);
  }),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((event: string, handler: (event: { payload: unknown }) => void) => {
    const set = handlers.get(event) ?? new Set();
    set.add(handler);
    handlers.set(event, set);
    return Promise.resolve(() => set.delete(handler));
  }),
}));

// A failure to start raises the standard dialog; nothing here is about dialogs.
vi.mock('../lib/globalErrorHandlers.js', () => ({ presentAppError: vi.fn() }));

// The second half of this file mounts the real `LiveTranscript` to pin where the
// control sits. These stubs keep that to the mount question.
vi.mock('../hooks/useTranscript.js', () => ({
  useTranscriptFinals: (meetingId: string) =>
    state.sentences.map((sentence) => ({
      id: sentence.id,
      meeting_id: meetingId,
      text: sentence.text,
      language: 'en',
      speaker_id: sentence.speakerId,
      turn_key: sentence.turnKey,
      start_ms: sentence.startMs,
      end_ms: sentence.endMs,
    })),
  useTranscriptPartial: () => null,
  subscribeToPartialText: () => () => undefined,
}));

vi.mock('../hooks/useIncrementalGroupedSentences.js', () => ({
  useIncrementalGroupedSentences: () => state.sentences,
}));

vi.mock('../hooks/useSpeakers.js', () => ({
  useSpeakers: () => ({
    speakers: [
      {
        id: 'cluster-a',
        meeting_id: 'm1',
        label: 'cluster-a',
        name: 'First voice',
        voice_profile_id: null,
        match_source: null,
      },
    ],
    provisionalSpeakerIds: new Set<string>(),
    speakerMap: new Map([['cluster-a', 'First voice']]),
    speakerStatusMap: new Map([['cluster-a', 'auto']]),
    speakerContinuationMap: new Map([['cluster-a', 'cluster:cluster-a']]),
  }),
}));

vi.mock('../hooks/useStickySpeakerNumbering.js', () => ({
  useStickySpeakerNumbering: (_meetingId: string | null, order: string[]) => order,
}));

vi.mock('../hooks/useSettings.js', () => ({
  useSettings: () => ({ settings: { maxSpeakers: 8 } }),
}));

vi.mock('../hooks/useCloudEntitlements.js', () => ({
  useCloudEntitlements: () => ({ status: { managedMode: false, config: null } }),
}));

vi.mock('./SessionRecoveryAction.js', () => ({ SessionRecoveryAction: () => null }));

vi.mock('../hooks/useVoiceTags.js', () => ({
  useVoiceTagResolver: () => () => null,
  voiceTagBudgetForSurface: ({ configuredMaxSpeakers }: { configuredMaxSpeakers?: number }) =>
    configuredMaxSpeakers ?? 0,
}));

const { SavedTranscriptRederiveAction } = await import('./SavedTranscriptRederiveAction.js');
const { LiveTranscript } = await import('./LiveTranscript.js');

/** Fires an event and flushes the status re-probe it triggers. */
async function emit(event: string, payload: unknown): Promise<void> {
  await act(async () => {
    for (const handler of handlers.get(event) ?? []) handler({ payload });
  });
}

function availableStatus(overrides: Partial<StatusPayload> = {}): StatusPayload {
  return {
    meetingId: 'm1',
    canRederive: true,
    segmentCount: 40,
    protectedCount: 0,
    inFlight: false,
    ...overrides,
  };
}

let container: HTMLDivElement;
let root: Root;

const ROOT = '[data-testid="saved-transcript-rederive"]';
const ACTION = '[data-testid="saved-transcript-rederive-action"]';
const OUTCOME = '[data-testid="saved-transcript-rederive-outcome"]';

/** Renders, then flushes the mount-time status probe. */
async function mount(meetingId = 'm1'): Promise<void> {
  await act(async () => {
    root.render(<SavedTranscriptRederiveAction meetingId={meetingId} />);
  });
}

function action(): HTMLButtonElement | null {
  return container.querySelector<HTMLButtonElement>(ACTION);
}

function text(selector: string): string {
  return container.querySelector<HTMLElement>(selector)?.textContent ?? '';
}

beforeEach(() => {
  state.status = availableStatus();
  state.statusError = null;
  state.startError = null;
  state.calls = [];
  handlers.clear();
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root.unmount());
  container.remove();
  vi.clearAllMocks();
});

describe('LUM-0224 — working out a saved meeting’s speakers again', () => {
  it('offers the action on a saved meeting whose audio is still there', async () => {
    await mount();

    expect(container.querySelector(ROOT)).not.toBeNull();
    expect(action()).not.toBeNull();
    expect(action()?.textContent ?? '').toMatch(/work out the speakers again/i);
  });

  it('replaces the frozen-transcript sentence rather than repeating it', async () => {
    await mount();

    // The old copy claimed Lumen never listens to the recording again. This
    // control is exactly that claim becoming false.
    expect(text(ROOT)).not.toMatch(/does not listen to this recording again/i);
    expect(text(ROOT)).toMatch(/decided while it was recorded/i);
  });

  it('says why in the same slot when the audio is gone, and offers no button', async () => {
    state.status = availableStatus({
      canRederive: false,
      blockedCode: 'audio_no_longer_available',
      blockedMessage: 'The recording for this session is no longer on disk.',
    });
    await mount();

    expect(text(ROOT)).toContain('The recording for this session is no longer on disk.');
    expect(action()).toBeNull();
  });

  it('warns up front when every line is one the reader set themselves', async () => {
    state.status = availableStatus({ segmentCount: 12, protectedCount: 12 });
    await mount();

    expect(text(ROOT)).toMatch(/every line here is one you set yourself/i);
    // Still their call: the warning does not take the action away.
    expect(action()).not.toBeNull();
  });

  it('passes the known speaker count only for the selected meeting', async () => {
    await mount();
    const input = container.querySelector<HTMLInputElement>('input[type="number"]');
    expect(input?.placeholder).toBe('Auto');
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, '2');
      input?.dispatchEvent(new Event('input', { bubbles: true }));
    });
    await act(async () => action()?.click());
    expect(state.calls).toContainEqual({
      command: 'rederive_speakers',
      args: { meetingId: 'm1', meeting_id: 'm1', expectedSpeakerCount: 2 },
    });
    await mount('m2');
    expect(container.querySelector<HTMLInputElement>('input[type="number"]')?.value).toBe('');
    await act(async () => action()?.click());
    expect(state.calls).toContainEqual({
      command: 'rederive_speakers',
      args: { meetingId: 'm2', meeting_id: 'm2' },
    });
  });

  it('shows that it is working, and offers a way to stop', async () => {
    await mount();
    await act(async () => {
      action()?.click();
    });
    await emit('speaker-rederivation-started', { meetingId: 'm1' });

    expect(text(ROOT)).toMatch(/listening to the recording/i);
    expect(action()?.textContent ?? '').toMatch(/stop/i);

    await act(async () => {
      action()?.click();
    });
    expect(state.calls.some((call) => call.command === 'rederive_speakers_cancel')).toBe(true);
  });

  it('does not announce anything while the run is still going', async () => {
    await mount();
    await act(async () => {
      action()?.click();
    });
    await emit('speaker-rederivation-started', { meetingId: 'm1' });

    // WCAG 4.1.3 as this surface already reads it: a live region that speaks on
    // every intermediate step is the flooding failure. Only the ending is a
    // completed state transition worth announcing.
    const live = container.querySelector<HTMLElement>(OUTCOME);
    expect(live?.textContent ?? '').toBe('');
    const working = container.querySelector<HTMLElement>(
      '[data-testid="saved-transcript-rederive-working"]'
    );
    expect(working).not.toBeNull();
    expect(working?.closest('[aria-live]')).toBeNull();
    expect(working?.closest('output')).toBeNull();
  });

  it('announces "nothing changed" as its own ending', async () => {
    await mount();
    await act(async () => {
      action()?.click();
    });
    await emit('speaker-rederivation-started', { meetingId: 'm1' });
    await emit('speaker-rederivation-finished', {
      meetingId: 'm1',
      status: 'unchanged',
      rowsExamined: 40,
      rowsRewritten: 0,
      rowsProtected: 0,
      speakersCreated: 0,
    });

    const live = container.querySelector<HTMLElement>(OUTCOME);
    expect(live?.tagName).toBe('OUTPUT');
    expect(live?.getAttribute('aria-live')).toBe('polite');
    expect(live?.textContent ?? '').toMatch(/nothing changed/i);
    expect(action()?.textContent ?? '').toMatch(/work out the speakers again/i);
  });

  it('announces how much changed, and how much was left alone', async () => {
    await mount();
    await act(async () => {
      action()?.click();
    });
    await emit('speaker-rederivation-finished', {
      meetingId: 'm1',
      status: 'changed',
      rowsExamined: 40,
      rowsRewritten: 12,
      rowsProtected: 3,
      speakersCreated: 1,
    });

    const announced = text(OUTCOME);
    expect(announced).toMatch(/12 of 40 lines/i);
    expect(announced).toMatch(/3 lines kept your own correction/i);
    // A split cluster can leave a meeting with a voice that has no name yet.
    // Discovering that by scrolling is worse than being told.
    expect(announced).toMatch(/1 new speaker/i);
  });

  it('says a stopped run is stopped, not that nothing changed', async () => {
    await mount();
    await act(async () => {
      action()?.click();
    });
    await emit('speaker-rederivation-finished', {
      meetingId: 'm1',
      status: 'cancelled',
      rowsExamined: 40,
      rowsRewritten: 0,
      rowsProtected: 0,
      speakersCreated: 0,
    });

    expect(text(OUTCOME)).toMatch(/stopped/i);
    expect(text(OUTCOME)).not.toMatch(/nothing changed/i);
  });

  it('clears the last ending when a new run starts', async () => {
    await mount();
    await act(async () => {
      action()?.click();
    });
    await emit('speaker-rederivation-finished', {
      meetingId: 'm1',
      status: 'unchanged',
      rowsExamined: 40,
      rowsRewritten: 0,
      rowsProtected: 0,
      speakersCreated: 0,
    });
    expect(text(OUTCOME)).toMatch(/nothing changed/i);

    await act(async () => {
      action()?.click();
    });

    // A second press with "Nothing changed" still sitting there reads as the
    // result of the run that is only just starting.
    expect(text(OUTCOME)).toBe('');
  });

  it('reports a failure in the reader’s words rather than a code', async () => {
    await mount();
    await act(async () => {
      action()?.click();
    });
    await emit('speaker-rederivation-failed', {
      meetingId: 'm1',
      code: 'audio_unreadable',
      message: 'The saved audio could not be read.',
    });

    expect(text(OUTCOME)).toContain('The saved audio could not be read.');
    expect(text(OUTCOME)).not.toContain('audio_unreadable');
  });

  it('ignores events belonging to a different session', async () => {
    await mount();
    await act(async () => {
      action()?.click();
    });
    await emit('speaker-rederivation-finished', {
      meetingId: 'another-meeting',
      status: 'changed',
      rowsExamined: 4,
      rowsRewritten: 4,
      rowsProtected: 0,
      speakersCreated: 0,
    });

    expect(text(OUTCOME)).toBe('');
    expect(action()?.textContent ?? '').toMatch(/stop/i);
  });

  it('keeps focus on the control across the whole run', async () => {
    await mount();
    const before = action();
    act(() => before?.focus());
    await act(async () => {
      before?.click();
    });
    await emit('speaker-rederivation-started', { meetingId: 'm1' });

    // The same node, so focus is never dropped on the floor mid-run.
    expect(document.activeElement).toBe(action());

    await emit('speaker-rederivation-finished', {
      meetingId: 'm1',
      status: 'unchanged',
      rowsExamined: 40,
      rowsRewritten: 0,
      rowsProtected: 0,
      speakersCreated: 0,
    });

    expect(document.activeElement).toBe(action());
    expect(action()?.textContent ?? '').toMatch(/work out the speakers again/i);
  });

  it('brings focus back to the control if a transition dropped it', async () => {
    await mount();
    const before = action();
    act(() => before?.focus());
    await act(async () => {
      before?.click();
    });
    // Simulates the control being re-created underneath a running pass.
    act(() => (document.activeElement as HTMLElement | null)?.blur());
    await emit('speaker-rederivation-finished', {
      meetingId: 'm1',
      status: 'changed',
      rowsExamined: 40,
      rowsRewritten: 1,
      rowsProtected: 0,
      speakersCreated: 0,
    });

    expect(document.activeElement).toBe(action());
  });

  it('picks up a pass already running when the transcript is opened', async () => {
    state.status = availableStatus({ canRederive: false, inFlight: true });
    await mount();

    expect(text(ROOT)).toMatch(/listening to the recording/i);
    expect(action()?.textContent ?? '').toMatch(/stop/i);
  });

  it('does not fall back into "working" when the finished run still reads as in flight', async () => {
    // The backend releases its in-flight claim *after* it emits the outcome
    // (`ipc/rederive.rs` holds the guard for the whole thread closure), so a
    // status re-probe fired by the finished event can legitimately still answer
    // `inFlight: true`. Adopting that would strand the reader on a Stop button
    // for a run that is already over.
    state.status = availableStatus({ canRederive: false, inFlight: true });
    await mount();
    expect(action()?.textContent ?? '').toMatch(/stop/i);

    await emit('speaker-rederivation-finished', {
      meetingId: 'm1',
      status: 'unchanged',
      rowsExamined: 40,
      rowsRewritten: 0,
      rowsProtected: 0,
      speakersCreated: 0,
    });

    expect(text(OUTCOME)).toMatch(/nothing changed/i);
    expect(action()?.textContent ?? '').toMatch(/work out the speakers again/i);
  });

  it('stays out of the way when the status probe itself fails', async () => {
    state.statusError = new Error('ipc down');
    await mount();

    // Better to show nothing than to promise an action that cannot be offered
    // or repeat a claim we can no longer verify.
    expect(container.querySelector(ROOT)).toBeNull();
  });

  it('uses theme tokens rather than hardcoded colours', async () => {
    await mount();

    const strip = container.querySelector<HTMLElement>(ROOT);
    expect(strip?.style.color).toBe('var(--lumen-text-secondary)');
    expect(strip?.style.borderColor).toBe('var(--lumen-glass-border)');
    // No literal hex or rgb() anywhere in the strip's inline styles.
    for (const element of container.querySelectorAll<HTMLElement>(`${ROOT}, ${ROOT} *`)) {
      expect(element.getAttribute('style') ?? '').not.toMatch(/#[0-9a-f]{3,8}\b|rgba?\(/i);
    }
  });

  it('takes the shared focus ring rather than inventing one', async () => {
    await mount();

    // WCAG 2.4.7 / 1.4.11 on this surface are already solved by one utility:
    // `.lumen-interactive-hover:focus-visible` paints the full-opacity accent
    // outline. Opting out here would be a control with no visible focus.
    expect(action()?.className ?? '').toContain('lumen-interactive-hover');
    expect(INDEX_CSS).toMatch(
      /\.lumen-interactive-hover:focus-visible[\s\S]{0,200}?\{[^}]*outline:\s*2px solid var\(--lumen-focus-ring\)/
    );
  });

  it('ships at least a 24px target and wraps for 400% reflow', async () => {
    await mount();

    const rule = INDEX_CSS.match(/\.lumen-rederive-action\s*\{([^}]*)\}/)?.[1];
    expect(rule).toBeDefined();
    expect(rule).toContain('min-height: 1.5rem');
    expect(rule).toContain('min-width: 1.5rem');
    // WCAG 1.4.10: at 400% zoom the strip must reflow to stacked lines rather
    // than force the transcript into a horizontal scroll.
    expect(container.querySelector<HTMLElement>(ROOT)?.className).toMatch(/flex-wrap/);
  });
});

/**
 * The second half: where the control sits. Rendered through `LiveTranscript`
 * because the mount gate is the same flag that chooses the stored-rows renderer.
 */
describe('LUM-0224 — where the control sits on a saved transcript', () => {
  function storedRows(): Sentence[] {
    return [
      {
        id: 'row-1',
        turnKey: 'turn-1',
        speakerId: 'cluster-a',
        startMs: 1_000,
        endMs: 1_900,
        text: 'Stored line one.',
        speakerUpdatedAt: null,
        speakerUpdateReason: null,
        isComplete: true,
      },
      {
        id: 'row-2',
        turnKey: 'turn-2',
        speakerId: 'cluster-a',
        startMs: 2_000,
        endMs: 2_900,
        text: 'Stored line two.',
        speakerUpdatedAt: null,
        speakerUpdateReason: null,
        isComplete: true,
      },
    ];
  }

  async function renderTranscript(props: Record<string, unknown>): Promise<void> {
    await act(async () => {
      root.render(<LiveTranscript meetingId="m1" {...props} />);
    });
  }

  beforeEach(() => {
    state.sentences = storedRows();
  });

  it('sits above the first line of a saved transcript', async () => {
    await renderTranscript({ isFollowingLiveRecording: false, compactChrome: true });

    const strip = container.querySelector<HTMLElement>(ROOT);
    const firstLine = container.querySelector<HTMLElement>('[data-transcript-line-key]');
    expect(strip).not.toBeNull();
    expect(firstLine).not.toBeNull();
    expect(
      (strip as HTMLElement).compareDocumentPosition(firstLine as HTMLElement) &
        Node.DOCUMENT_POSITION_FOLLOWING
    ).toBeTruthy();
  });

  it('appears on the Audio Playback transcript too — the same stored rows', async () => {
    await renderTranscript({ onSeek: () => undefined });

    expect(container.querySelector(ROOT)).not.toBeNull();
  });

  it('never appears while the meeting is recording', async () => {
    await renderTranscript({ isFollowingLiveRecording: true, isActive: true, compactChrome: true });

    expect(container.querySelector(ROOT)).toBeNull();
  });

  it('stays away when there is no transcript to re-attribute', async () => {
    state.sentences = [];
    await renderTranscript({ isFollowingLiveRecording: false, compactChrome: true });

    expect(container.querySelector(ROOT)).toBeNull();
  });

  it('leaves no trace of the sentence it replaced', async () => {
    await renderTranscript({ isFollowingLiveRecording: false, compactChrome: true });

    expect(container.querySelector('[data-testid="saved-transcript-engine-note"]')).toBeNull();
    expect(container.textContent ?? '').not.toMatch(/does not listen to this recording again/i);
  });

  // Independent accessibility review: the control pulled focus back when a run
  // ended even though the reader had deliberately moved elsewhere, which
  // contradicts this strip's own promise that they can keep reading.
  it('does not pull focus back when the reader has moved elsewhere', async () => {
    const elsewhere = document.createElement('input');
    document.body.appendChild(elsewhere);
    try {
      await mount();
      await act(async () => {
        action()?.click();
      });
      await emit('speaker-rederivation-started', { meetingId: 'm1' });

      elsewhere.focus();
      expect(document.activeElement).toBe(elsewhere);

      await emit('speaker-rederivation-finished', {
        meetingId: 'm1',
        outcome: 'changed',
        rowsChanged: 3,
        rowsProtected: 0,
      });

      expect(document.activeElement).toBe(elsewhere);
    } finally {
      elsewhere.remove();
    }
  });
});
