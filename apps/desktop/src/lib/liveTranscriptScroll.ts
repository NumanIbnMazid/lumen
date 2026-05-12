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
 * Extra `scrollTop` after geometric centre for playback transcript jumps
 * (deep link, large scrub). Nudges the active line slightly higher in the
 * viewport; helps WebView rounding and transcript chrome so the glow does
 * not sit on the row above.
 */
export const PLAYBACK_ACTIVE_LINE_VERTICAL_BIAS_PX = 40;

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
  /**
   * Added to the ideal `scrollTop` before clamping. Playback uses
   * {@link PLAYBACK_ACTIVE_LINE_VERTICAL_BIAS_PX}; tests omit for pure geometry.
   */
  scrollTopOffsetPx?: number;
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
  const bias = input.scrollTopOffsetPx ?? 0;
  const maxScrollTop = Math.max(0, input.scrollHeight - input.containerHeight);
  return Math.max(0, Math.min(maxScrollTop, idealScrollTop + bias));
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
    scrollTopOffsetPx: PLAYBACK_ACTIVE_LINE_VERTICAL_BIAS_PX,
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
 * Robustly centre `target` inside `container` even when the container
 * uses a virtualised list whose layout shifts in response to the
 * scroll itself.
 *
 * Why a single scroll write isn't enough: setting `container.scrollTop = X`
 * dispatches a `scroll` event → React state update → re-render. If the
 * re-render's new virtualization window unmounts the rows above the
 * viewport, the resulting top-spacer height (computed from estimates
 * or older cached measurements) almost always differs from the actual
 * cumulative heights those rows occupied. That difference shifts
 * every rendered row up or down by tens to hundreds of pixels —
 * including our target — and the browser, seeing `scrollHeight` shrink,
 * may also clamp `scrollTop` to a value smaller than what we wrote.
 * Net result: the centred row ends up below (or above) the viewport.
 *
 * The fix is to *keep checking*. Each animation frame we read the
 * target's actual `getBoundingClientRect()`, compute its offset from
 * the container's centre, and nudge `scrollTop` by that delta. After
 * two consecutive frames where the target is within
 * `CENTER_TOLERANCE_PX` of centre we stop. After `SETTLE_MAX_FRAMES`
 * we stop unconditionally — even on a pathological case, ~166 ms of
 * correction is preferable to spinning forever.
 *
 * Returns a handle so the caller can cancel the loop if the active
 * line changes mid-settle (e.g. the playback clock advances to a new
 * sentence while we're still settling on the previous one).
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
      // Already centred. Two stable frames in a row → apply playback bias
      // (same nudge as {@link computeCenteringScrollTop} with offset) and stop.
      stableFrames++;
      if (stableFrames >= SETTLE_STABLE_FRAMES_NEEDED) {
        const maxScrollTop = Math.max(0, container.scrollHeight - container.clientHeight);
        const biased = Math.min(
          maxScrollTop,
          container.scrollTop + PLAYBACK_ACTIVE_LINE_VERTICAL_BIAS_PX
        );
        if (biased !== container.scrollTop) {
          container.scrollTop = biased;
          onScrollTopCommitted?.(biased);
        } else {
          onScrollTopCommitted?.(container.scrollTop);
        }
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
