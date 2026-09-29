/**
 * Live transcript “stick to bottom”: smooth programmatic scroll fires many scroll events
 * and often outlasts a short timeout, so the scroll handler mistakes mid-animation positions
 * for “user scrolled up”. Use instant scroll for auto-follow and suppress the handler briefly.
 */

/** Ignore `onScroll` updates right after we set `scrollTop` (layout + one paint). */
export const LIVE_TAIL_SCROLL_SUPPRESS_MS = 180;

/** Smooth `scrollIntoView` can take 500ms+; keep handler suppressed for the full animation. */
export const SMOOTH_JUMP_SUPPRESS_MS = 950;

/**
 * Both follows write two frames after they are asked for, and the reader can
 * scroll away in between. `stillFollowing` is asked at the moment of the write,
 * so a reader who left in those frames is not pulled back.
 */
export function scheduleInstantScrollToBottom(
  scrollEl: HTMLElement | null,
  suppressUntilMsRef: { current: number },
  stillFollowing: () => boolean
): void {
  if (!scrollEl) return;
  suppressUntilMsRef.current = Date.now() + LIVE_TAIL_SCROLL_SUPPRESS_MS;
  requestAnimationFrame(() => {
    requestAnimationFrame(() => {
      if (!stillFollowing()) return;
      scrollEl.scrollTop = Math.max(0, scrollEl.scrollHeight - scrollEl.clientHeight);
    });
  });
}

/**
 * Stable fingerprint for "did the live-tail content change?" — flips when the
 * tail sentence id changes OR when its text grows (partial extending the same
 * sentence). Using only the id misses partial growth on the same sentence —
 * that's the "last lines get hidden because no auto-scroll fired" bug.
 */
export function liveTailContentFingerprint(
  sentences: ReadonlyArray<{ id: string; text: string; isComplete: boolean }>
): string {
  if (sentences.length === 0) return 'empty';
  const tail = sentences[sentences.length - 1];
  if (!tail) return 'empty';
  return `${sentences.length}:${tail.id}:${tail.text.length}:${tail.isComplete ? '1' : '0'}`;
}

/**
 * rAF-coalesced live-tail follower. Multiple partials in the same frame
 * collapse into a single `scrollTop` write, and the write always reads the
 * freshest `scrollHeight` after layout (double rAF). Pass the same
 * `scheduledRef` across calls so a burst of partials never queues redundant
 * rAFs.
 */
export function followLiveTail(
  scrollEl: HTMLElement | null,
  suppressUntilMsRef: { current: number },
  scheduledRef: { current: boolean },
  /** Checked when the write happens: a reader who scrolled away since is left alone. */
  stillFollowing: () => boolean
): void {
  if (!scrollEl) return;
  if (scheduledRef.current) return;
  scheduledRef.current = true;
  requestAnimationFrame(() => {
    requestAnimationFrame(() => {
      scheduledRef.current = false;
      if (!scrollEl.isConnected) return;
      if (!stillFollowing()) return;
      const target = Math.max(0, scrollEl.scrollHeight - scrollEl.clientHeight);
      if (Math.abs(scrollEl.scrollTop - target) < 1) return;
      suppressUntilMsRef.current = Date.now() + LIVE_TAIL_SCROLL_SUPPRESS_MS;
      scrollEl.scrollTop = target;
    });
  });
}

export function distanceFromBottom(el: HTMLElement): number {
  return el.scrollHeight - el.scrollTop - el.clientHeight;
}

/**
 * Scroll `scroller` so `child` is visible — prefers the transcript panel’s own
 * `overflow` container over `Element.scrollIntoView`, which often walks outer
 * flex ancestors and misses nested scrollports on session detail layouts.
 */
export function scrollChildIntoScroller(
  scroller: HTMLElement,
  child: HTMLElement,
  block: 'center' | 'start' = 'center'
): void {
  const scRect = scroller.getBoundingClientRect();
  const chRect = child.getBoundingClientRect();
  const childTopInContent = chRect.top - scRect.top + scroller.scrollTop;
  const maxScroll = Math.max(0, scroller.scrollHeight - scroller.clientHeight);
  let next: number;
  if (block === 'start') {
    next = childTopInContent - 8;
  } else {
    next = childTopInContent - scroller.clientHeight / 2 + chRect.height / 2;
  }
  scroller.scrollTop = Math.max(0, Math.min(next, maxScroll));
}

/**
 * Vertically align the center of `row` with the center of the transcript **card**
 * (header + scroll body). Session detail tabs use a short header above the list;
 * centering only inside `scrollEl` leaves the highlight visually low in the panel.
 */
export function scrollRowToCenterInTranscriptShell(
  shell: HTMLElement | null,
  scrollEl: HTMLElement,
  row: HTMLElement
): void {
  if (!shell || shell.clientHeight <= 0 || scrollEl.clientHeight <= 0) {
    scrollChildIntoScroller(scrollEl, row, 'center');
    return;
  }
  const shellRect = shell.getBoundingClientRect();
  const rowRect = row.getBoundingClientRect();
  const shellMidY = shellRect.top + shellRect.height / 2;
  const rowMidY = rowRect.top + rowRect.height / 2;
  const delta = rowMidY - shellMidY;
  const maxScroll = Math.max(0, scrollEl.scrollHeight - scrollEl.clientHeight);
  scrollEl.scrollTop = Math.max(0, Math.min(scrollEl.scrollTop + delta, maxScroll));
}
