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

export interface CenteringScrollInput {
  /** Target row's `getBoundingClientRect().top` in viewport coordinates. */
  targetTop: number;
  /** Target row height in px. */
  targetHeight: number;
  /** Scroll container's `getBoundingClientRect().top` in viewport coordinates. */
  containerTop: number;
  /** Scroll container's current `scrollTop`. */
  currentScrollTop: number;
  /** Scroll container's `clientHeight` (visible area). */
  containerHeight: number;
  /** Scroll container's `scrollHeight` (total scrollable height). */
  scrollHeight: number;
}

/**
 * Compute the `scrollTop` that places the target row at the **vertical
 * center** of the scroll container, clamped to the legal scroll range.
 *
 * Why this exists: native `Element.scrollIntoView({ block: 'center' })`
 * on a deeply-nested row inside a virtualised list often silently no-ops
 * when (a) a parent has `overflow: hidden`, (b) the virtualization
 * window just expanded in the same render so spacer heights are still
 * settling, or (c) the WebView under Tauri implements the algorithm
 * differently from the spec. Direct `scrollTop` math sidesteps all
 * three: we own the read, the arithmetic, and the write.
 *
 * The function is pure — passes raw numbers in, returns the desired
 * scrollTop. The DOM wrapper [`centerActiveLineInContainer`] handles
 * actually reading rects and applying the result so this part stays
 * trivially unit-testable.
 */
export function computeCenteringScrollTop(input: CenteringScrollInput): number {
  const targetTopInContainer = input.targetTop - input.containerTop + input.currentScrollTop;
  const idealScrollTop =
    targetTopInContainer - Math.max(0, input.containerHeight - input.targetHeight) / 2;
  const maxScrollTop = Math.max(0, input.scrollHeight - input.containerHeight);
  return Math.max(0, Math.min(maxScrollTop, idealScrollTop));
}

/**
 * Scroll `container` so `target` is vertically centred inside it.
 *
 * Returns `false` when either ref is unattached so callers can retry
 * on the next animation frame (e.g. while a virtualization-window
 * expansion is still committing). Uses direct `scrollTop` assignment
 * for `'auto'` and `container.scrollTo({ behavior: 'smooth' })` for
 * `'smooth'` — both bypass the broken `scrollIntoView` path.
 */
export function centerActiveLineInContainer(
  container: HTMLElement | null,
  target: HTMLElement | null,
  behavior: ScrollBehavior = 'auto'
): boolean {
  if (!container || !target) return false;
  const containerRect = container.getBoundingClientRect();
  const targetRect = target.getBoundingClientRect();
  const top = computeCenteringScrollTop({
    targetTop: targetRect.top,
    targetHeight: targetRect.height,
    containerTop: containerRect.top,
    currentScrollTop: container.scrollTop,
    containerHeight: container.clientHeight,
    scrollHeight: container.scrollHeight,
  });
  if (behavior === 'smooth') {
    container.scrollTo({ top, behavior: 'smooth' });
  } else {
    container.scrollTop = top;
  }
  return true;
}
