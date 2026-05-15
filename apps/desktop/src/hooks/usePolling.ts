import { useEffect, useRef } from 'react';

export interface UsePollingOptions {
  /** When true, skip ticks while `document.visibilityState !== 'visible'`. */
  pauseWhenHidden?: boolean;
  /** When true, skip ticks while `navigator.onLine === false`. */
  pauseWhenOffline?: boolean;
}

/**
 * Lightweight `setInterval`-style polling hook that:
 *  - latches the latest `fn` in a ref (no stale closures, deps stay `[]`),
 *  - tears down + restarts only when `active` or `intervalMs` actually change,
 *  - optionally pauses when the tab/window is hidden or the device is offline.
 *
 * The first call is fired immediately when `active` becomes true (mirrors the
 * pattern most call sites used previously: load-once, then poll).
 */
export function usePolling(
  fn: () => void | Promise<void>,
  active: boolean,
  intervalMs: number,
  opts?: UsePollingOptions
): void {
  const fnRef = useRef(fn);
  fnRef.current = fn;

  const pauseWhenHidden = opts?.pauseWhenHidden ?? false;
  const pauseWhenOffline = opts?.pauseWhenOffline ?? false;

  useEffect(() => {
    if (!active) return;
    if (!Number.isFinite(intervalMs) || intervalMs <= 0) return;

    const shouldRun = (): boolean => {
      if (pauseWhenHidden && typeof document !== 'undefined') {
        if (document.visibilityState !== 'visible') return false;
      }
      if (pauseWhenOffline && typeof navigator !== 'undefined') {
        if (!navigator.onLine) return false;
      }
      return true;
    };

    const tick = () => {
      if (!shouldRun()) return;
      void fnRef.current();
    };

    // Fire immediately so callers don't need a separate `void fn()` line.
    tick();

    const timer = window.setInterval(tick, intervalMs);
    return () => {
      window.clearInterval(timer);
    };
  }, [active, intervalMs, pauseWhenHidden, pauseWhenOffline]);
}
