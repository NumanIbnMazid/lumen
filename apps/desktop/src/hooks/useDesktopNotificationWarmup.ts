import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { useEffect } from 'react';
import { recapNotificationBody, shouldNotifyRecapReady } from '../lib/recapNotification.js';

/**
 * Ask for OS notification permission, and then actually use it (LUM-0260).
 *
 * This hook asked for the permission from the day it shipped, with a comment
 * promising "summary ready" toasts, and `sendNotification` appeared nowhere in
 * the repository. Asking someone for a permission you never use is a small
 * dishonesty in the product, and it also trains people to deny the next prompt.
 */
export function useDesktopNotificationWarmup() {
  useEffect(() => {
    let cancelled = false;

    void (async () => {
      try {
        const mod = await import('@tauri-apps/plugin-notification');
        if (cancelled) return;
        const ok = await mod.isPermissionGranted();
        if (cancelled) return;
        if (!ok) {
          await mod.requestPermission();
        }
      } catch {
        /* Not in Tauri webview or notifications unavailable */
      }
    })();

    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    const stop = listen<{ meetingId?: string }>('summary-complete', ({ payload }) => {
      void (async () => {
        try {
          const mod = await import('@tauri-apps/plugin-notification');
          const permissionGranted = await mod.isPermissionGranted();
          // Focus is read at delivery, not at subscribe: the reader may have
          // switched away during the minutes a recap takes.
          const windowFocused = await getCurrentWindow().isFocused();
          if (cancelled) return;
          if (!shouldNotifyRecapReady({ permissionGranted, windowFocused, succeeded: true })) {
            return;
          }
          let title: string | null = null;
          if (payload?.meetingId) {
            const meeting = await invoke<{ title?: string | null } | null>('get_meeting', {
              id: payload.meetingId,
            }).catch(() => null);
            title = meeting?.title ?? null;
          }
          if (cancelled) return;
          await mod.sendNotification({
            title: 'Lumen',
            body: recapNotificationBody(title),
          });
        } catch {
          /* A notification that cannot be sent must never break the recap. */
        }
      })();
    });

    return () => {
      cancelled = true;
      void stop.then((un) => un()).catch(() => {});
    };
  }, []);
}
