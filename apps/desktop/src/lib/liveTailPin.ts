import { type RefObject, useCallback, useEffect, useRef } from 'react';

/**
 * Whether live captions keep following the newest line — one decision shared
 * by every live surface (the recording window, the main window, the overlay).
 *
 * ## Why a scroll event alone cannot say the reader scrolled away
 *
 * The rule used to be distance only: a scroll event that finds the view 96 px
 * or more above the bottom means the reader left. Measured in the real app
 * (LUM-0294): each committed caption draws the list twice about 2 ms apart and
 * the first drawing is shorter. WebKit pulls the scroll position up to fit it,
 * and the scroll event reporting that move is handled only after the list has
 * grown back — 82–106 px above the bottom with nobody touching anything. The
 * recording window stopped following about eight seconds into every recording.
 *
 * So a scroll event counts as the reader's only when the reader used a scroll
 * input recently (wheel or trackpad, keys, pointer, touch, a focus move), or
 * when nothing in the list changed since the previous scroll event — assistive
 * technology scrolls without any input event this code can see, and a quiet
 * list is where that scroll must still be honoured.
 *
 * WebKit on macOS also has no CSS scroll anchoring (`overflow-anchor`), so no
 * stylesheet keeps the view at the bottom for us; the follow is always done in
 * code.
 */

/** At or within this many px of the bottom the view is at the newest line. */
export const LIVE_TAIL_AT_BOTTOM_PX = 8;
/** A reader scroll that leaves the view this far from the bottom stops following. */
export const LIVE_TAIL_LEFT_BOTTOM_PX = 96;
/** How long after a scroll input a scroll event is still attributed to the reader. */
export const READER_SCROLL_INTENT_MS = 1_000;

export interface LiveTailScrollObservation {
  /** `scrollHeight - scrollTop - clientHeight` when the scroll event is handled. */
  distancePx: number;
  /** The reader used a scroll input within {@link READER_SCROLL_INTENT_MS}, or is holding the pointer down. */
  readerActive: boolean;
  /** The list's content changed since the previous scroll event was handled. */
  contentChanged: boolean;
}

export interface LiveTailScrollVerdict {
  /** Keep following the newest line. */
  pinned: boolean;
  /** The view moved while following and the reader did not move it: go back to the bottom. */
  repin: boolean;
}

export function judgeLiveTailScroll(
  pinned: boolean,
  observation: LiveTailScrollObservation
): LiveTailScrollVerdict {
  if (observation.distancePx <= LIVE_TAIL_AT_BOTTOM_PX) return { pinned: true, repin: false };
  if (!pinned) return { pinned: false, repin: false };
  if (!observation.readerActive && observation.contentChanged) {
    return { pinned: true, repin: true };
  }
  if (observation.distancePx >= LIVE_TAIL_LEFT_BOTTOM_PX) return { pinned: false, repin: false };
  return { pinned: true, repin: false };
}

/** What {@link useLiveTailScrollSignals} saw since it was last asked. */
export interface LiveTailScrollSignals {
  readerActive: boolean;
  contentChanged: boolean;
}

/**
 * Records, for one scroll container, whether the reader is using a scroll
 * input and whether the list's content changed. The returned function reads
 * both and resets the content flag, so call it once per handled scroll event —
 * including one a surface then ignores as its own programmatic scroll.
 */
export function useLiveTailScrollSignals(
  scrollRef: RefObject<HTMLElement | null>
): () => LiveTailScrollSignals {
  const lastInputAtRef = useRef(Number.NEGATIVE_INFINITY);
  const pointerHeldRef = useRef(false);
  const contentChangedRef = useRef(false);

  useEffect(() => {
    const element = scrollRef.current;
    if (!element) return;
    const noteInput = () => {
      lastInputAtRef.current = performance.now();
    };
    const pointerDown = () => {
      pointerHeldRef.current = true;
      noteInput();
    };
    const pointerUp = () => {
      if (!pointerHeldRef.current) return;
      pointerHeldRef.current = false;
      noteInput();
    };
    const inputEvents = ['wheel', 'touchstart', 'touchmove', 'keydown', 'focusin'] as const;
    for (const type of inputEvents) {
      element.addEventListener(type, noteInput, { passive: true });
    }
    element.addEventListener('pointerdown', pointerDown, { passive: true });
    window.addEventListener('pointerup', pointerUp, { passive: true });
    window.addEventListener('pointercancel', pointerUp, { passive: true });
    const observer = new MutationObserver(() => {
      contentChangedRef.current = true;
    });
    observer.observe(element, {
      childList: true,
      subtree: true,
      characterData: true,
      attributes: true,
    });
    return () => {
      for (const type of inputEvents) element.removeEventListener(type, noteInput);
      element.removeEventListener('pointerdown', pointerDown);
      window.removeEventListener('pointerup', pointerUp);
      window.removeEventListener('pointercancel', pointerUp);
      observer.disconnect();
    };
  }, [scrollRef]);

  return useCallback(() => {
    const contentChanged = contentChangedRef.current;
    contentChangedRef.current = false;
    const readerActive =
      pointerHeldRef.current ||
      performance.now() - lastInputAtRef.current < READER_SCROLL_INTENT_MS;
    return { readerActive, contentChanged };
  }, []);
}
