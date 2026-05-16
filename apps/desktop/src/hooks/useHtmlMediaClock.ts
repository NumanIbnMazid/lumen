import { useEffect, useState } from 'react';

export interface HtmlMediaClockMs {
  positionMs: number;
  durationMs: number;
}

export type HtmlMediaClockOptions = {
  /** Used when `HTMLMediaElement.duration` is NaN/Infinity (common for loopback HTTP on WebView2). */
  durationFallbackMs?: number | null;
};

export function readHtmlMediaClockMs(
  el: HTMLMediaElement,
  durationFallbackMs?: number | null
): HtmlMediaClockMs {
  const t = el.currentTime;
  const d = el.duration;
  let durationMs = Number.isFinite(d) && d > 0 ? Math.round(d * 1000) : 0;
  if (durationMs === 0 && durationFallbackMs != null && durationFallbackMs > 0) {
    durationMs = Math.round(durationFallbackMs);
  }
  const positionMs = Number.isFinite(t) ? Math.round(t * 1000) : 0;
  const clampedPosition = durationMs > 0 ? Math.min(positionMs, durationMs) : positionMs;
  return { positionMs: clampedPosition, durationMs };
}

/**
 * Low-latency playhead reader for `<audio>` / `<video>`: samples `currentTime` and `duration` from
 * the **live DOM node** each animation frame plus on standard media events.
 *
 * React state (`useState`) is updated only when millisecond-rounded values change, so parents can
 * drive karaoke sliders without trusting coalesced `timeupdate` in WebViews.
 */
export function useHtmlMediaClock(
  element: HTMLMediaElement | null,
  options?: HtmlMediaClockOptions
): HtmlMediaClockMs {
  const durationFallbackMs = options?.durationFallbackMs ?? null;
  const [clock, setClock] = useState<HtmlMediaClockMs>({ positionMs: 0, durationMs: 0 });

  useEffect(() => {
    if (!element) {
      setClock({ positionMs: 0, durationMs: 0 });
      return;
    }

    const sync = () => {
      const next = readHtmlMediaClockMs(element, durationFallbackMs);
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
    let running = false;
    const stopLoop = () => {
      if (!running) return;
      running = false;
      cancelAnimationFrame(frame);
      frame = 0;
    };
    const loop = () => {
      if (!running) return;
      sync();
      frame = requestAnimationFrame(loop);
    };
    const startLoop = () => {
      if (running) return;
      running = true;
      frame = requestAnimationFrame(loop);
    };
    if (!element.paused) startLoop();

    const onPlay = () => startLoop();
    const onPauseLike = () => stopLoop();
    const onSeeked = () => {
      if (element.paused) stopLoop();
    };
    element.addEventListener('play', onPlay);
    element.addEventListener('playing', onPlay);
    element.addEventListener('pause', onPauseLike);
    element.addEventListener('ended', onPauseLike);
    element.addEventListener('seeked', onSeeked);

    return () => {
      stopLoop();
      for (const e of evs) element.removeEventListener(e, sync);
      element.removeEventListener('play', onPlay);
      element.removeEventListener('playing', onPlay);
      element.removeEventListener('pause', onPauseLike);
      element.removeEventListener('ended', onPauseLike);
      element.removeEventListener('seeked', onSeeked);
    };
  }, [element, durationFallbackMs]);

  return clock;
}
