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
