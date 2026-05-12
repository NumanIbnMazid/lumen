import { useEffect, useRef, useState } from 'react';

export interface HtmlMediaClockMs {
  positionMs: number;
  durationMs: number;
}

const ZERO_CLOCK: HtmlMediaClockMs = { positionMs: 0, durationMs: 0 };

function readClock(el: HTMLMediaElement): HtmlMediaClockMs {
  const t = el.currentTime;
  const d = el.duration;
  return {
    positionMs: Number.isFinite(t) ? Math.round(t * 1000) : 0,
    durationMs: Number.isFinite(d) && d > 0 ? Math.round(d * 1000) : 0,
  };
}

/**
 * Samples `<audio>` / `<video>` `currentTime` / `duration` from the live DOM
 * each animation frame (plus media events). State updates only when rounded ms
 * change.
 *
 * When `element` changes, re-seed **in render** (`lastElementRef` pattern) so
 * consumers never paint one frame of stale `{0,0}` before `useEffect` attaches
 * listeners.
 */
export function useHtmlMediaClock(element: HTMLMediaElement | null): HtmlMediaClockMs {
  const [clock, setClock] = useState<HtmlMediaClockMs>(() =>
    element ? readClock(element) : ZERO_CLOCK
  );

  // Mid-life `element` swap: re-seed in this render (initial `useState` runs once at mount).
  const lastElementRef = useRef<HTMLMediaElement | null>(element);
  let effectiveClock = clock;
  if (lastElementRef.current !== element) {
    const next = element ? readClock(element) : ZERO_CLOCK;
    if (clock.positionMs !== next.positionMs || clock.durationMs !== next.durationMs) {
      setClock(next);
      effectiveClock = next;
    }
    lastElementRef.current = element;
  }

  useEffect(() => {
    if (!element) {
      setClock(ZERO_CLOCK);
      return;
    }

    const sync = () => {
      const next = readClock(element);
      setClock((prev) =>
        prev.positionMs === next.positionMs && prev.durationMs === next.durationMs ? prev : next
      );
    };

    sync();

    const evs = [
      'timeupdate',
      'seeked',
      'loadedmetadata',
      'durationchange',
      'play',
      'playing',
      'pause',
      'ended',
      'ratechange',
    ] as const;
    for (const e of evs) element.addEventListener(e, sync);

    let frame = 0;
    const loop = () => {
      sync();
      frame = requestAnimationFrame(loop);
    };
    frame = requestAnimationFrame(loop);

    return () => {
      cancelAnimationFrame(frame);
      for (const e of evs) element.removeEventListener(e, sync);
    };
  }, [element]);

  return effectiveClock;
}
