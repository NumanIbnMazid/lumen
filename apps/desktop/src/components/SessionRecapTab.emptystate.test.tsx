// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

/**
 * LUM-0152 — the Recap tab on a session that produced no transcript.
 *
 * Synthetic terminal session: status done, encrypted recording present,
 * zero transcript segments, and a durable plan-block reason. The prior UI
 * showed the user a yellow
 * "An unexpected problem occurred" banner with a **"Create recap"** button
 * underneath that could only fail.
 *
 * These are unit-tier assertions over the rendered DOM. They pin the copy and
 * the affordances; they are not evidence that the running app behaves this way
 * (see the handoff for the live-run tier).
 */

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

/**
 * One event, several listeners. `SessionRecapTab`, `useMeetingRecoveryStatus`
 * and `SessionRecoveryAction` all subscribe to `summary-error`; a single-slot
 * mock keeps only the last one and silently makes assertions about the recap
 * banner pass or fail for the wrong reason.
 */
const handlers = new Map<string, Set<(event: { payload: unknown }) => void>>();

function emit(event: string, payload: unknown): void {
  for (const handler of handlers.get(event) ?? []) handler({ payload });
}

type RecoveryStatusMock = {
  meetingId: string;
  mode: string;
  segmentCount: number;
  canRecover: boolean;
  requiresConfirmation: boolean;
  audioPresent: boolean;
  audioBytes: number;
  audioUnencrypted: boolean;
  inTrash: boolean;
  inFlight: boolean;
  captureFailure?: { code: string; reason?: string | null; atMs?: number } | null;
};

let recoveryStatus: RecoveryStatusMock = {
  meetingId: 'm1',
  mode: 'recovery',
  segmentCount: 0,
  canRecover: true,
  requiresConfirmation: false,
  audioPresent: true,
  audioBytes: 6_500_000,
  audioUnencrypted: false,
  inTrash: false,
  inFlight: false,
  captureFailure: { code: 'plan_blocked', reason: 'subscription_inactive', atMs: 1 },
};

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((command: string) => {
    if (command === 'get_summary') return Promise.resolve(null);
    if (command === 'list_summary_versions') return Promise.resolve([]);
    if (command === 'meeting_recovery_status') return Promise.resolve(recoveryStatus);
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

vi.mock('react-router-dom', () => ({
  useLocation: () => ({ state: null }),
  useNavigate: () => vi.fn(),
}));

vi.mock('../hooks/useSettings.js', () => ({
  useSettings: () => ({
    settings: {
      summaryTemplate: 'smart_recap',
      summaryCustomTemplates: [],
      summaryOutputLanguage: 'en',
      summaryDetailLevel: 'standard',
    },
    save: vi.fn(),
  }),
}));

vi.mock('./RecapTemplatePicker.js', () => ({
  RecapTemplatePicker: () => <button type="button">Smart Recap</button>,
}));

vi.mock('./SummaryTemplateManagerModal.js', () => ({
  SummaryTemplateManagerModal: () => null,
}));

vi.mock('./SummaryMarkdownEditor.js', async () => {
  const React = await import('react');
  return {
    SummaryMarkdownEditor: React.forwardRef(
      ({ markdown }: { markdown: string }, _ref: React.ForwardedRef<unknown>) => (
        <pre>{markdown}</pre>
      )
    ),
  };
});

import { SessionRecapTab } from './SessionRecapTab.js';

let container: HTMLDivElement;
let root: Root;

async function flush(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
  });
}

async function render(isLive = false): Promise<void> {
  await act(async () => {
    root.render(<SessionRecapTab meetingId="m1" isLive={isLive} onReloadSession={vi.fn()} />);
  });
  await flush();
}

function buttonLabelled(text: string): HTMLButtonElement | undefined {
  return [...container.querySelectorAll('button')].find((b) => b.textContent?.includes(text));
}

beforeEach(() => {
  handlers.clear();
  recoveryStatus = {
    meetingId: 'm1',
    mode: 'recovery',
    segmentCount: 0,
    canRecover: true,
    requiresConfirmation: false,
    audioPresent: true,
    audioBytes: 6_500_000,
    audioUnencrypted: false,
    inTrash: false,
    inFlight: false,
    captureFailure: { code: 'plan_blocked', reason: 'subscription_inactive', atMs: 1 },
  };
  const stored = new Map<string, string>();
  vi.stubGlobal('localStorage', {
    getItem: (key: string) => stored.get(key) ?? null,
    setItem: (key: string, value: string) => stored.set(key, value),
    removeItem: (key: string) => stored.delete(key),
    clear: () => stored.clear(),
    key: (index: number) => [...stored.keys()][index] ?? null,
    get length() {
      return stored.size;
    },
  } satisfies Storage);
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root.unmount());
  container.remove();
  vi.clearAllMocks();
  vi.unstubAllGlobals();
});

describe('Recap tab on a session that captured nothing', () => {
  it('names the recorded reason in the same words as the in-recording banner', async () => {
    await render();

    expect(container.textContent).toContain('Live captions were blocked for this session');
    expect(container.textContent).toContain('Live captions need an active Lumen plan');
    expect(container.textContent).toContain('Settings → Storage & backup');
    expect(container.textContent).not.toContain('An unexpected problem occurred');
  });

  it('does not offer a recap action that cannot succeed, and says why', async () => {
    await render();

    expect(buttonLabelled('Create recap')).toBeUndefined();
    expect(container.textContent).toContain('A recap is written from the transcript');

    const generate = buttonLabelled('Generate recap');
    expect(generate).toBeInstanceOf(HTMLButtonElement);
    expect(generate?.disabled).toBe(true);
    // A disabled control must still expose its reason: `disabled:pointer-events-none`
    // suppresses the native tooltip, so assistive tech needs the description.
    expect(generate?.getAttribute('aria-describedby')).toBe('recap-needs-transcript');
    expect(container.querySelector('#recap-needs-transcript')?.textContent).toContain(
      'nothing to summarise'
    );
  });

  it('offers the one action that can work — transcribe from the saved audio', async () => {
    await render();

    const recover = buttonLabelled('Transcribe from saved audio');
    expect(recover).toBeInstanceOf(HTMLButtonElement);
    expect(container.textContent).toContain('6.2 MB');
  });

  it('announces the empty state instead of silently swapping it in', async () => {
    await render();

    const live = container.querySelector('output[aria-live="polite"]');
    expect(live).not.toBeNull();
    expect(live?.textContent).toContain('Live captions were blocked');
  });

  it('admits ignorance when no reason was recorded, without saying "unexpected"', async () => {
    recoveryStatus.captureFailure = null;
    await render();

    expect(container.textContent).toContain('This session has no transcript');
    expect(container.textContent).toContain('did not record why');
    expect(container.textContent).not.toContain('An unexpected problem occurred');
    // The action still stands: not knowing the cause does not make the audio
    // unrecoverable.
    expect(buttonLabelled('Transcribe from saved audio')).toBeInstanceOf(HTMLButtonElement);
  });

  it('reports a vendor outage as a vendor outage, not as the user’s fault', async () => {
    recoveryStatus.captureFailure = { code: 'transcription_unavailable' };
    await render();

    expect(container.textContent).toContain('Transcription could not run for this session');
    expect(container.textContent).toContain('you can try transcription again');
  });

  it('keeps the normal Create-recap invitation on a session that has a transcript', async () => {
    recoveryStatus.segmentCount = 812;
    recoveryStatus.mode = 'reprocess';
    recoveryStatus.requiresConfirmation = true;
    recoveryStatus.captureFailure = null;
    await render();

    expect(container.textContent).toContain('Turn this recording into a useful recap');
    expect(buttonLabelled('Create recap')).toBeInstanceOf(HTMLButtonElement);
    expect(buttonLabelled('Generate recap')?.disabled).toBe(false);
  });

  it('does not accuse a live session of being empty in its first seconds', async () => {
    await render(true);

    expect(container.textContent).not.toContain('Live captions were blocked for this session');
    expect(container.textContent).toContain('Turn this recording into a useful recap');
  });

  it('uses the classified reason from summary-error rather than the unknown fallback', async () => {
    await render();

    await act(async () => {
      emit('summary-error', {
        meetingId: 'm1',
        message: 'Transcription produced no usable lines.',
        code: 'no_speech_detected',
        reason: null,
      });
    });
    await flush();

    expect(container.textContent).toContain('found nothing it could transcribe');
    expect(container.textContent).not.toContain('An unexpected problem occurred');
  });

  it('keeps recap available and gives the provider fix when a transcript already exists', async () => {
    recoveryStatus.segmentCount = 3;
    recoveryStatus.mode = 'reprocess';
    recoveryStatus.captureFailure = { code: 'transcription_unavailable' };
    await render();

    await act(async () => {
      emit('summary-error', {
        meetingId: 'm1',
        message: 'Claude Code was not found. Install it and sign in.',
        code: 'recap_failed',
      });
    });
    await flush();

    expect(container.textContent).toContain('Personal AI');
    expect(container.textContent).not.toContain('transcription service was unavailable');
    expect(buttonLabelled('Generate recap')?.disabled).toBe(false);
  });

  it('classifies a storage failure even when the event code is unknown', async () => {
    await render();

    await act(async () => {
      emit('summary-error', {
        meetingId: 'm1',
        message: 'insert_summary: disk full',
        code: 'unknown',
      });
    });
    await flush();

    expect(container.textContent).toContain('The disk is full');
  });
});
