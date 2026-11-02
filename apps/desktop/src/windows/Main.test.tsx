// @vitest-environment happy-dom
/**
 * LUM-0236 review finding 2: the cross-window contract Pulse's "Go to Cloud
 * & sync" affordance depends on was pinned by nothing — a typo in the event
 * name on either side produces exactly the bug this ticket fixes (a button
 * that does nothing) with every other test in the change still green. This
 * is the TypeScript half of the pin; `event_name_matches_the_typescript_side`
 * in `recording.rs` is the Rust half.
 */
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

type EventHandler = (event: { payload: unknown }) => void;
const handlers = new Map<string, EventHandler>();
const navigateMock = vi.fn();

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(() => Promise.resolve(null)) }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((name: string, handler: EventHandler) => {
    handlers.set(name, handler);
    return Promise.resolve(() => handlers.delete(name));
  }),
}));
vi.mock('react-router-dom', () => ({
  Outlet: () => null,
  useNavigate: () => navigateMock,
}));
// Every other dependency `Main` mounts is irrelevant to this contract and
// mocked out so this file tests only the listener wiring, not the whole shell.
vi.mock('../hooks/useKeyboardShortcuts.js', () => ({ useKeyboardShortcuts: () => {} }));
vi.mock('../hooks/useDesktopNotificationWarmup.js', () => ({
  useDesktopNotificationWarmup: () => {},
}));
vi.mock('../hooks/useOnlineCloudSync.js', () => ({ useOnlineCloudSync: () => {} }));
vi.mock('../components/SettingsSaveStatus.js', () => ({ SettingsSaveStatus: () => null }));
vi.mock('../components/Sidebar.js', () => ({ Sidebar: () => null }));
vi.mock('../components/CloudSyncActivityIndicator.js', () => ({
  CloudSyncActivityIndicator: () => null,
}));
vi.mock('../lib/meetingSummaryPipelineStorage.js', () => ({ writePipelineState: vi.fn() }));

const { Main } = await import('./Main.js');
const { OPEN_CLOUD_SYNC_SETTINGS_EVENT } = await import('../lib/crossWindowEvents.js');

let container: HTMLDivElement | null = null;
let root: Root | null = null;

async function flush() {
  await new Promise<void>((r) => setTimeout(r, 0));
}

beforeEach(() => {
  handlers.clear();
  navigateMock.mockClear();
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root?.unmount());
  container?.remove();
  container = null;
  root = null;
});

describe('Main — the cross-window Storage & backup route (LUM-0236)', () => {
  it('registers a listener for the exact event name Rust emits', async () => {
    await act(async () => {
      root?.render(<Main />);
      await flush();
    });
    // Pinned as a literal, not by asserting against the same constant this
    // file imports — a value drift in the constant without updating this
    // literal (and, separately, the Rust side) would otherwise pass silently.
    expect(OPEN_CLOUD_SYNC_SETTINGS_EVENT).toBe('open-cloud-sync-settings');
    expect(handlers.has('open-cloud-sync-settings')).toBe(true);
  });

  it('navigates to Settings → Storage & backup when the event fires', async () => {
    await act(async () => {
      root?.render(<Main />);
      await flush();
    });
    const handler = handlers.get(OPEN_CLOUD_SYNC_SETTINGS_EVENT);
    expect(handler).toBeDefined();
    act(() => handler?.({ payload: undefined }));
    expect(navigateMock).toHaveBeenCalledTimes(1);
    expect(navigateMock).toHaveBeenCalledWith('/settings?tab=cloudSync');
  });

  it('does not navigate before the event fires', async () => {
    await act(async () => {
      root?.render(<Main />);
      await flush();
    });
    expect(navigateMock).not.toHaveBeenCalled();
  });
});
