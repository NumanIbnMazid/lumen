import { useEffect } from 'react';

/**
 * Prompts for OS notification permission when possible so “summary ready” toasts
 * can appear while the app is in the background (first visit to the main shell).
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
}
