import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useEffect } from 'react';
import { useNavigate } from 'react-router-dom';
import { useRecordingStable } from './useRecording.js';

/**
 * Application-menu commands, executed in the main webview (LUM-0176).
 *
 * This hook used to bind `keydown` directly. Two problems with that, both fixed
 * by moving the bindings into the native menu (`src-tauri/src/app_menu.rs`):
 *
 * 1. **The shortcuts were invisible.** Nothing in the app told the user they
 *    existed; the menu bar was Tauri's stock default with no application command
 *    at all. For a keyboard-only or VoiceOver user the menu bar is often the only
 *    way to discover — and reach — a command.
 * 2. **They were dead where they were needed most.** This hook is mounted only in
 *    `windows/Main.tsx`, so none of it worked in the `pulse` webview, which is the
 *    window the user is looking at while a meeting records. macOS menu
 *    accelerators are delivered app-wide, so they work from Pulse too. That is the
 *    whole reason Stop Recording finally has a keyboard route.
 *
 * Keeping a `keydown` listener alongside the menu would DOUBLE-FIRE every
 * accelerator — and a doubled ⌘N is two `start_recording` calls. So the listener
 * is gone rather than merely narrowed.
 *
 * Rust sends the events; it never invokes the recording commands itself, because
 * `useRecording` is a module-scope singleton store and calling the IPC behind its
 * back would leave the UI's status out of sync with the recorder.
 */
export function useKeyboardShortcuts() {
  const navigate = useNavigate();
  const { start, stop, pause, resume, status, meetingId } = useRecordingStable();

  useEffect(() => {
    let cancelled = false;
    const unlisteners: Array<() => void> = [];

    void listen<string>('menu-navigate', ({ payload }) => {
      if (cancelled) return;
      const route = (payload ?? '').trim();
      if (route.startsWith('/')) navigate(route);
    }).then((fn) => (cancelled ? fn() : unlisteners.push(fn)));

    void listen<string>('menu-command', ({ payload }) => {
      if (cancelled) return;
      switch (payload) {
        case 'menu:start-recording':
          // The menu item is always enabled — enabling/disabling it from Rust
          // would need the recording status mirrored into the menu, a second
          // source of truth. The guard lives here instead, next to the state
          // that is actually authoritative.
          if (status === 'idle') void start();
          break;
        case 'menu:stop-recording':
          if (status === 'recording' || status === 'paused') void stop();
          break;
        case 'menu:toggle-pause':
          if (status === 'recording') void pause();
          else if (status === 'paused') void resume();
          break;
        case 'menu:open-pulse':
          if (meetingId) void invoke('open_pulse_window', { meetingId }).catch(() => {});
          break;
        default:
          break;
      }
    }).then((fn) => (cancelled ? fn() : unlisteners.push(fn)));

    return () => {
      cancelled = true;
      for (const fn of unlisteners) fn();
    };
  }, [navigate, start, stop, pause, resume, status, meetingId]);
}
