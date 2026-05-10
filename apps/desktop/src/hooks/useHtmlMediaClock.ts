import { useEffect, useState } from 'react';

export interface HtmlMediaClockMs {
  positionMs: number;
  durationMs: number;
}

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
 */
export function useHtmlMediaClock(element: HTMLMediaElement | null): HtmlMediaClockMs {
  const [clock, setClock] = useState<HtmlMediaClockMs>({ positionMs: 0, durationMs: 0 });

  useEffect(() => {
    if (!element) {
      setClock({ positionMs: 0, durationMs: 0 });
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

  return clock;
}
