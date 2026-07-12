// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let listCalls = 0;
let profiles: Array<{ id: string; name: string }> = [];
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string) => {
    if (cmd === 'list_voice_library_profiles') {
      listCalls += 1;
      return Promise.resolve(profiles);
    }
    return Promise.resolve(undefined);
  }),
}));

const speakerUpdatedHandlers = new Set<(e: { payload: unknown }) => void>();
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((event: string, handler: (e: { payload: unknown }) => void) => {
    if (event === 'speaker-updated') speakerUpdatedHandlers.add(handler);
    return Promise.resolve(() => speakerUpdatedHandlers.delete(handler));
  }),
}));

import { useVoiceLibraryProfiles } from './useVoiceLibrary.js';

let latest: ReturnType<typeof useVoiceLibraryProfiles> | null = null;
function Probe() {
  latest = useVoiceLibraryProfiles();
  return null;
}
function emitSpeakerUpdated() {
  for (const h of speakerUpdatedHandlers) h({ payload: 'mock-1' });
}
async function micro() {
  await act(async () => {
    for (let i = 0; i < 6; i++) await Promise.resolve();
  });
}

describe('useVoiceLibraryProfiles debounce + reference stability (LUM-0101 #3)', () => {
  let container: HTMLDivElement;
  let root: Root;
  beforeEach(() => {
    vi.useFakeTimers();
    listCalls = 0;
    latest = null;
    profiles = [{ id: 'vp-1', name: 'Alice' }];
    speakerUpdatedHandlers.clear();
    container = document.createElement('div');
    root = createRoot(container);
  });
  afterEach(() => {
    act(() => root.unmount());
    vi.useRealTimers();
    vi.clearAllMocks();
  });

  it('coalesces a burst of speaker-updated events into ONE reload', async () => {
    await act(async () => {
      root.render(<Probe />);
    });
    await micro();
    expect(listCalls).toBe(1); // initial load

    // A burst of 5 events within the debounce window → still one extra load.
    await act(async () => {
      for (let i = 0; i < 5; i++) emitSpeakerUpdated();
    });
    await act(async () => {
      vi.advanceTimersByTime(80);
    });
    await micro();
    expect(listCalls).toBe(2); // exactly one coalesced reload, not five
  });

  it('keeps the same array reference when the reload returns unchanged data', async () => {
    await act(async () => {
      root.render(<Probe />);
    });
    await micro();
    const first = latest;

    // Reload with identical data → reference must be PRESERVED so memoized
    // consumers (SpeakerQuickPicker) don't churn — this is the actual fix goal.
    await act(async () => {
      emitSpeakerUpdated();
      vi.advanceTimersByTime(80);
    });
    await micro();
    expect(latest).toBe(first); // same reference kept on a no-op reload

    // Reload with CHANGED data → new reference + a render.
    profiles = [
      { id: 'vp-1', name: 'Alice' },
      { id: 'vp-2', name: 'Bob' },
    ];
    await act(async () => {
      emitSpeakerUpdated();
      vi.advanceTimersByTime(80);
    });
    await micro();
    expect(latest).not.toBe(first);
    expect(latest?.length).toBe(2);
  });
});
