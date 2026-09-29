import { type RefObject, useEffect, useMemo, useRef } from 'react';
import { distanceFromBottom } from './liveTranscriptScroll.js';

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
 * So a scroll event counts as the reader's only when the reader recently used
 * an input that can move the view up (an upward wheel or trackpad scroll, an
 * upward scroll key, a press on the list's scrollbar or a drag across it, a
 * touch that drags it up, a focus move into it), or
 * when nothing in the list changed since the previous scroll event — assistive
 * technology scrolls without any input event this code can see, and a quiet
 * list is where that scroll must still be honoured. Input that moves the view
 * down cannot take it away from the newest line, so it never counts: a reader
 * who has just scrolled back to the bottom must not lose the follow to the
 * next caption's layout move.
 *
 * WebKit on macOS also has no CSS scroll anchoring (`overflow-anchor`), so no
 * stylesheet keeps the view at the bottom for us; the follow is always done in
 * code.
 *
 * Known limit: while the list keeps changing — somebody is speaking — a scroll
 * with no input behind it, such as VoiceOver's, is taken for a layout move and
 * put back on the newest line, however far it went. Telling the two apart
 * needs a signal this code does not have yet (LUM-0297).
 */

/** At or within this many px of the bottom the view is at the newest line. */
export const LIVE_TAIL_AT_BOTTOM_PX = 8;
/**
 * A scroll the reader made that leaves the view more than this far from the
 * bottom stops following — the same bar the wheel handlers use, so a short
 * trackpad flick or one arrow-key press up is enough.
 */
export const LIVE_TAIL_READER_LEFT_PX = 24;
/**
 * A scroll with no input behind it, on a list that did not change, stops
 * following only this far from the bottom (assistive technology scrolls
 * without an input event this code can see).
 */
export const LIVE_TAIL_LEFT_BOTTOM_PX = 96;
/** How long after a scroll input a scroll event is still attributed to the reader. */
export const READER_SCROLL_INTENT_MS = 1_000;
/** A press on a caption that moves this far is a drag (a text selection), not a click. */
const PRESS_DRAG_PX = 4;

export interface LiveTailScrollObservation {
  /** `scrollHeight - scrollTop - clientHeight` when the scroll event is handled. */
  distancePx: number;
  /**
   * The reader used a scroll input within {@link READER_SCROLL_INTENT_MS}, or
   * is pressing the list's scrollbar or dragging across it.
   */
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
  if (observation.readerActive) {
    return { pinned: observation.distancePx <= LIVE_TAIL_READER_LEFT_PX, repin: false };
  }
  if (observation.contentChanged) return { pinned: true, repin: true };
  if (observation.distancePx >= LIVE_TAIL_LEFT_BOTTOM_PX) return { pinned: false, repin: false };
  return { pinned: true, repin: false };
}

/** What {@link useLiveTailScrollSignals} saw since it was last asked. */
export interface LiveTailScrollSignals {
  readerActive: boolean;
  contentChanged: boolean;
}

/** One scroll container's signals, from {@link useLiveTailScrollSignals}. */
export interface LiveTailScrollSignalReader {
  /**
   * Reads both signals and resets the content flag, so call it once per
   * handled scroll event — including one a surface then ignores as its own
   * programmatic scroll.
   */
  take: () => LiveTailScrollSignals;
  /**
   * Drops the reader's earlier input. Call it when the reader asks to go back
   * to the newest line: a wheel from just before the press is not the reader
   * leaving again, and it must not turn the jump's own scrolling, or a layout
   * move during it, into a verdict against following.
   */
  forget: () => void;
}

/**
 * A key that scrolls the list up. Only these count: End, Page Down, the down
 * arrow and Space move the view toward the newest line, never away from it.
 */
function scrollsUp(event: KeyboardEvent): boolean {
  switch (event.key) {
    case 'ArrowUp':
    case 'PageUp':
    case 'Home':
      return true;
    case ' ':
    case 'Spacebar':
      return event.shiftKey;
    default:
      return false;
  }
}

function isTextEntry(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  return target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement;
}

/**
 * A key that scrolls the list up: aimed at the list itself or at the page (the
 * list is not focusable, so after a click on it keys go to the body), and not
 * taken by anything else. Space on a button, arrows in a menu or a select, and
 * typing in a field are not the reader scrolling — counting them let a key on
 * the Pause button stop the follow at the next committed caption.
 */
function isUpwardScrollKeyFor(list: HTMLElement, event: KeyboardEvent): boolean {
  if (event.defaultPrevented || !scrollsUp(event)) return false;
  const target = event.target;
  if (isTextEntry(target)) return false;
  return (
    target === document.body ||
    target === document.documentElement ||
    (target instanceof Node && list.contains(target))
  );
}

/**
 * Records, for one scroll container, whether the reader is using a scroll
 * input and whether the list's content changed.
 *
 * Scroll keys are heard on the window (see {@link isUpwardScrollKeyFor}).
 */
export function useLiveTailScrollSignals(
  scrollRef: RefObject<HTMLElement | null>,
  /**
   * Called whenever the list's content changes. A pane passes a follow here:
   * a change no caption event announces — a speaker's label arriving, a line
   * joining a group — can grow the list after the last follow, and at the end
   * of a meeting nothing else would bring the newest line back into view.
   */
  onListChange?: () => void
): LiveTailScrollSignalReader {
  const lastInputAtRef = useRef(Number.NEGATIVE_INFINITY);
  const pointerHeldRef = useRef(false);
  const contentChangedRef = useRef(false);
  const onListChangeRef = useRef(onListChange);
  onListChangeRef.current = onListChange;

  useEffect(() => {
    const element = scrollRef.current;
    if (!element) return;
    const noteInput = () => {
      lastInputAtRef.current = performance.now();
    };
    const wheel = (event: WheelEvent) => {
      // A downward wheel — including a trackpad's momentum, which keeps coming
      // for a moment after the view reaches the bottom — is not counted.
      if (event.deltaY < 0) noteInput();
    };
    // A press is the reader scrolling when it lands on the list's scrollbar —
    // right of its content box, where WebKit targets the list itself — or once
    // it drags (a text selection carries the view along). A plain click on a
    // caption or on the list's empty padding is not: counting it let a caption
    // committed during the click stop the follow (native run 9).
    let press: { x: number; y: number } | null = null;
    const pointerDown = (event: PointerEvent) => {
      press = { x: event.clientX, y: event.clientY };
      if (event.target !== element) return;
      const x = event.clientX - element.getBoundingClientRect().left;
      if (x < element.clientLeft + element.clientWidth) return;
      pointerHeldRef.current = true;
      noteInput();
    };
    const pointerMove = (event: PointerEvent) => {
      if (!press || pointerHeldRef.current) return;
      const moved = Math.hypot(event.clientX - press.x, event.clientY - press.y);
      if (!(moved >= PRESS_DRAG_PX)) return;
      pointerHeldRef.current = true;
      noteInput();
    };
    const pointerUp = () => {
      if (!press) return;
      press = null;
      if (!pointerHeldRef.current) return;
      pointerHeldRef.current = false;
      // Let go with the view on the newest line — the scrollbar dragged back
      // down — the reader is staying, not leaving.
      if (distanceFromBottom(element) <= LIVE_TAIL_AT_BOTTOM_PX) {
        lastInputAtRef.current = Number.NEGATIVE_INFINITY;
      } else {
        noteInput();
      }
    };
    // A release the window never sees (focus left mid-press) must not leave
    // the reader "holding" the list for good.
    const pointerLost = () => {
      press = null;
      pointerHeldRef.current = false;
    };
    // Focus moving into the list can scroll it, so it counts — unless a plain
    // press in progress moved it there (a click on a caption in a list the
    // focus rescue made focusable is still just a click).
    const focusIn = () => {
      if (press && !pointerHeldRef.current) return;
      noteInput();
    };
    const scrollKey = (event: KeyboardEvent) => {
      if (isUpwardScrollKeyFor(element, event)) noteInput();
    };
    let touchY: number | null = null;
    const touchStart = (event: TouchEvent) => {
      touchY = event.touches[0]?.clientY ?? null;
    };
    const touchMove = (event: TouchEvent) => {
      const y = event.touches[0]?.clientY;
      if (y === undefined) return;
      // A finger moving down drags the view up, away from the newest line; a
      // swipe back down to it moves the finger up and is not counted.
      if (touchY !== null && y > touchY) noteInput();
      touchY = y;
    };
    element.addEventListener('focusin', focusIn, { passive: true });
    element.addEventListener('touchstart', touchStart, { passive: true });
    element.addEventListener('touchmove', touchMove, { passive: true });
    element.addEventListener('wheel', wheel, { passive: true });
    element.addEventListener('pointerdown', pointerDown, { passive: true });
    window.addEventListener('pointermove', pointerMove, { passive: true });
    window.addEventListener('pointerup', pointerUp, { passive: true });
    window.addEventListener('pointercancel', pointerUp, { passive: true });
    window.addEventListener('keydown', scrollKey, { passive: true });
    window.addEventListener('blur', pointerLost);
    document.addEventListener('visibilitychange', pointerLost);
    const observer = new MutationObserver(() => {
      contentChangedRef.current = true;
      onListChangeRef.current?.();
    });
    observer.observe(element, {
      childList: true,
      subtree: true,
      characterData: true,
      attributes: true,
    });
    return () => {
      element.removeEventListener('focusin', focusIn);
      element.removeEventListener('touchstart', touchStart);
      element.removeEventListener('touchmove', touchMove);
      element.removeEventListener('wheel', wheel);
      element.removeEventListener('pointerdown', pointerDown);
      window.removeEventListener('pointermove', pointerMove);
      window.removeEventListener('pointerup', pointerUp);
      window.removeEventListener('pointercancel', pointerUp);
      window.removeEventListener('keydown', scrollKey);
      window.removeEventListener('blur', pointerLost);
      document.removeEventListener('visibilitychange', pointerLost);
      observer.disconnect();
    };
  }, [scrollRef]);

  return useMemo(
    () => ({
      take: () => {
        const contentChanged = contentChangedRef.current;
        contentChangedRef.current = false;
        const readerActive =
          pointerHeldRef.current ||
          performance.now() - lastInputAtRef.current < READER_SCROLL_INTENT_MS;
        return { readerActive, contentChanged };
      },
      forget: () => {
        lastInputAtRef.current = Number.NEGATIVE_INFINITY;
      },
    }),
    []
  );
}
