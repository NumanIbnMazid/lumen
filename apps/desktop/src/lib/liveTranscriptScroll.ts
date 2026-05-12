/**
 * Live transcript stick-to-bottom: programmatic scroll still fires `scroll`
 * events; suppress the handler briefly so follow-mode does not drop.
 */

/** Ignore `onScroll` right after we assign `scrollTop` (layout + one paint). */
export const LIVE_TAIL_SCROLL_SUPPRESS_MS = 180;

/** Smooth `scrollTo` can take 500ms+; keep the handler suppressed for the full run. */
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
 * Sentence-index delta above which re-centre uses instant scroll (deep link,
 * scrub) instead of smooth karaoke. Conservative; raise slowly if playback
 * feels jerky.
 */
export const PLAYBACK_SCROLL_JUMP_THRESHOLD = 3;

/**
 * `'auto'` on first centre after mount or large index jumps; `'smooth'` for
 * small adjacent advances during playback.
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
 * Desired `scrollTop` to vertically centre a row, clamped. Prefer this over
 * `scrollIntoView` inside virtualised + WebView layouts (no-ops / wrong scroll).
 */
export function computeCenteringScrollTop(input: CenteringScrollInput): number {
  const targetTopInContainer = input.targetTop - input.containerTop + input.currentScrollTop;
  const idealScrollTop =
    targetTopInContainer - Math.max(0, input.containerHeight - input.targetHeight) / 2;
  const maxScrollTop = Math.max(0, input.scrollHeight - input.containerHeight);
  return Math.max(0, Math.min(maxScrollTop, idealScrollTop));
}

/**
 * Centre `target` in `container`; `'auto'` assigns `scrollTop`, `'smooth'`
 * uses `scrollTo`. Returns false if refs are not attached (caller may retry).
 */
export function centerActiveLineInContainer(
  container: HTMLElement | null,
  target: HTMLElement | null,
  behavior: ScrollBehavior = 'auto',
  /** When the virtualizer mirrors `scrollTop` in React state, call this so the next render's window matches the DOM immediately. */
  onScrollTopCommitted?: (scrollTop: number) => void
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
    onScrollTopCommitted?.(top);
  } else {
    container.scrollTop = top;
    onScrollTopCommitted?.(container.scrollTop);
  }
  return true;
}

/** Tolerance (px) for "target is already at the centre" — under this and we stop correcting. */
const CENTER_TOLERANCE_PX = 4;
/** Max frames the settle loop will keep checking before giving up. */
const SETTLE_MAX_FRAMES = 10;
/** Frames in a row the target must remain centred before we declare success and stop. */
const SETTLE_STABLE_FRAMES_NEEDED = 2;

export interface SettleHandle {
  /** Cancel the in-flight settle loop (e.g. when the component unmounts or the active sentence changes). */
  cancel(): void;
}

/**
 * RAF loop: nudge `scrollTop` until the target sits centred, correcting for
 * virtualiser layout shifts after programmatic scroll. Cancel via returned
 * handle when the active line changes.
 */
export function settleActiveLineToCenter(
  getContainer: () => HTMLElement | null,
  getTarget: () => HTMLElement | null,
  /** Keep React `scrollTop` mirror in sync with every programmatic write (virtualizer input). */
  onScrollTopCommitted?: (scrollTop: number) => void
): SettleHandle {
  let rafId: number | null = null;
  let cancelled = false;
  let framesRemaining = SETTLE_MAX_FRAMES;
  let stableFrames = 0;

  const step = () => {
    rafId = null;
    if (cancelled) return;
    const container = getContainer();
    const target = getTarget();
    if (!container || !target) {
      // Refs not yet attached — try again next frame so long as we
      // haven't burned our whole budget.
      if (framesRemaining-- > 0) {
        rafId = requestAnimationFrame(step);
      }
      return;
    }

    const containerRect = container.getBoundingClientRect();
    const targetRect = target.getBoundingClientRect();
    const targetCentre = targetRect.top + targetRect.height / 2;
    const containerCentre = containerRect.top + containerRect.height / 2;
    const offset = targetCentre - containerCentre;

    if (Math.abs(offset) < CENTER_TOLERANCE_PX) {
      // Already centred. Two stable frames in a row → we're done.
      stableFrames++;
      if (stableFrames >= SETTLE_STABLE_FRAMES_NEEDED) {
        onScrollTopCommitted?.(container.scrollTop);
        return;
      }
    } else {
      stableFrames = 0;
      const maxScrollTop = Math.max(0, container.scrollHeight - container.clientHeight);
      const next = Math.max(0, Math.min(maxScrollTop, container.scrollTop + offset));
      if (container.scrollTop !== next) {
        container.scrollTop = next;
        onScrollTopCommitted?.(next);
      }
    }

    if (framesRemaining-- > 0) {
      rafId = requestAnimationFrame(step);
    }
  };

  // First step runs synchronously so the user sees the scroll land in
  // the same frame the active sentence changed. Subsequent corrections
  // queue on `requestAnimationFrame`.
  step();

  return {
    cancel() {
      cancelled = true;
      if (rafId !== null) cancelAnimationFrame(rafId);
    },
  };
}
