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
 * Low-latency playhead reader for `<audio>` / `<video>`: samples `currentTime` and `duration` from
 * the **live DOM node** each animation frame plus on standard media events.
 *
 * React state (`useState`) is updated only when millisecond-rounded values change, so parents can
 * drive karaoke sliders without trusting coalesced `timeupdate` in WebViews.
 *
 * When `element` transitions from `null` to a media node, the clock is re-seeded **synchronously
 * inside render** (React's documented "store information from previous renders" pattern). Without
 * that, the first render after wiring up the element surfaces a stale `{0, 0}` for one paint
 * cycle while the listener-setup `useEffect` is still queued. Consumers like `LiveTranscript`'s
 * playback-highlight effect would briefly act on `positionMs = 0` and scroll the transcript to
 * sentence 0 before the real playhead arrived one render later — a visible double-jump.
 */
export function useHtmlMediaClock(element: HTMLMediaElement | null): HtmlMediaClockMs {
  const [clock, setClock] = useState<HtmlMediaClockMs>(() =>
    element ? readClock(element) : ZERO_CLOCK
  );

  // Detect mid-life `element` transitions and re-seed `clock` in the same render so consumers
  // never see a stale `{0, 0}` paint. `useState` initialisers run only once at mount; this
  // covers the (more common) case where the audio element is mounted *after* the component.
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
