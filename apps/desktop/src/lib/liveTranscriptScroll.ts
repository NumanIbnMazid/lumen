/**
 * Live transcript “stick to bottom”: smooth programmatic scroll fires many scroll events
 * and often outlasts a short timeout, so the scroll handler mistakes mid-animation positions
 * for “user scrolled up”. Use instant scroll for auto-follow and suppress the handler briefly.
 */

/** Ignore `onScroll` updates right after we set `scrollTop` (layout + one paint). */
export const LIVE_TAIL_SCROLL_SUPPRESS_MS = 180;

/** Smooth `scrollIntoView` can take 500ms+; keep handler suppressed for the full animation. */
export const SMOOTH_JUMP_SUPPRESS_MS = 950;

export function scheduleInstantScrollToBottom(
  scrollEl: HTMLElement | null,
  suppressUntilMsRef: { current: number }
): void {
  if (!scrollEl) return;
  suppressUntilMsRef.current = Date.now() + LIVE_TAIL_SCROLL_SUPPRESS_MS;
  requestAnimationFrame(() => {
    requestAnimationFrame(() => {
      scrollEl.scrollTop = Math.max(0, scrollEl.scrollHeight - scrollEl.clientHeight);
    });
  });
}

export function distanceFromBottom(el: HTMLElement): number {
  return el.scrollHeight - el.scrollTop - el.clientHeight;
}

/**
 * Threshold above which a playback-driven highlight re-center is treated
 * as a **jump** rather than a steady-state karaoke advance. Adjacent
 * advances (1–3 sentences) feel best with smooth scrolling; larger
 * jumps — typically a deep-link `?t=` landing or a chapter scrub — need
 * **instant** scrolling because a smooth `scrollIntoView` racing the
 * very re-render that produced the new highlight index can land the
 * scroll short of the target and leave the highlighted line below the
 * visible viewport.
 *
 * The number is conservative; raise it cautiously if karaoke ever
 * starts feeling jerky during normal playback.
 */
export const PLAYBACK_SCROLL_JUMP_THRESHOLD = 3;

/**
 * Decide how a karaoke re-center should scroll given the previously
 * centered sentence index (`prevIdx`, or `-1` on the very first
 * re-center after mount) and the new active sentence index
 * (`nextIdx`).
 *
 * - First re-center after mount → `'auto'` (instant). The transcript
 *   needs to "land here" reliably; a smooth scroll racing the seek
 *   event's re-render frequently undershoots the target.
 * - Large jump (more than `PLAYBACK_SCROLL_JUMP_THRESHOLD` sentences)
 *   → `'auto'`. Deep-link landings, scrubbing, chapter jumps.
 * - Steady-state advance → `'smooth'`. The audio is playing and the
 *   user is reading along; a calm scroll feels right.
 */
export function chooseSeekBehavior(prevIdx: number, nextIdx: number): ScrollBehavior {
  if (prevIdx < 0) return 'auto';
  if (!Number.isFinite(prevIdx) || !Number.isFinite(nextIdx)) return 'auto';
  return Math.abs(nextIdx - prevIdx) > PLAYBACK_SCROLL_JUMP_THRESHOLD ? 'auto' : 'smooth';
}
