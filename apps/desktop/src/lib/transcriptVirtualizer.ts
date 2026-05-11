/**
 * Lightweight, dependency-free virtualizer for the transcript sentence list.
 *
 * The transcript can contain thousands of rows on long sessions. Rendering
 * each row as a DOM node causes paint stalls and scroll jank. Instead, we
 * render only a windowed range of rows and use top/bottom spacer divs to
 * preserve the scroll height of the virtual list.
 *
 * Row heights are variable (sentence length, multi-line wraps, speaker chips).
 * To avoid the bookkeeping cost of a full per-row measurement cache, we use
 * a running average of measured heights and let the spacers' height be an
 * estimate. This is "good enough" for transcript UX:
 *
 *   - the scroll bar thumb roughly matches absolute position,
 *   - active-line scroll-into-view works because the active row is always
 *     inside the windowed range when it's the playback target (the caller
 *     keeps the window centered on the active index, see `recenterRange`),
 *   - stick-to-bottom works because once `lastIndex` is in range, the
 *     bottom spacer is 0.
 *
 * Decision (per `docs/06-MAAGS.md` §6 dependency policy): write < 100 LOC
 * ourselves rather than pulling in `react-window` / `@tanstack/react-virtual`.
 */

/** Default per-row height (px) used before any measurement lands. Tuned to the
 *  typical sentence row in `LiveTranscript` (~3 lines of text + speaker chip). */
export const DEFAULT_ESTIMATED_ROW_HEIGHT_PX = 56;

/** Below this row count the simple non-virtualized path is used. The cost of
 *  rendering ~200 rows at once is acceptable and avoids the rare regression
 *  where a perfectly-aligned active line scrolls out of view. */
export const VIRTUALIZATION_THRESHOLD_ROWS = 200;

export interface VirtualWindow {
  /** Inclusive first index in the rendered window. */
  firstIndex: number;
  /** Exclusive end index in the rendered window. */
  endIndex: number;
  /** Height of the top spacer (px) representing the rows before `firstIndex`. */
  topSpacerPx: number;
  /** Height of the bottom spacer (px) representing the rows after `endIndex`. */
  bottomSpacerPx: number;
}

export interface ComputeWindowInput {
  totalRows: number;
  /** Scroll position of the viewport in px (matches `scrollTop`). */
  scrollTopPx: number;
  /** Viewport height in px (matches the scroll container `clientHeight`). */
  viewportPx: number;
  /** Average measured row height in px. Falls back to the default. */
  estimatedRowHeightPx?: number;
  /** Extra rows to render above / below the strict viewport (smoother scroll). */
  overscanRows?: number;
}

/**
 * Compute the visible window + spacer heights for a virtualized list.
 *
 * The algorithm:
 *   1. Convert scrollTop / viewport into a row range using the estimated row
 *      height (uniform per row in this estimate; real heights vary but the
 *      cumulative error is bounded by the viewport size).
 *   2. Expand the range by `overscanRows` on each side so the user can scroll
 *      a bit without seeing blank rows mid-frame.
 *   3. Clamp to [0, totalRows] and compute the spacer pixel heights from the
 *      unrendered ranges.
 */
export function computeVirtualWindow(input: ComputeWindowInput): VirtualWindow {
  const total = Math.max(0, Math.floor(input.totalRows));
  const rowH = Math.max(1, input.estimatedRowHeightPx ?? DEFAULT_ESTIMATED_ROW_HEIGHT_PX);
  const viewport = Math.max(0, input.viewportPx);
  const scroll = Math.max(0, input.scrollTopPx);
  const overscan = Math.max(0, Math.floor(input.overscanRows ?? 12));

  if (total === 0) {
    return { firstIndex: 0, endIndex: 0, topSpacerPx: 0, bottomSpacerPx: 0 };
  }

  const visibleStart = Math.floor(scroll / rowH);
  const visibleCount = Math.ceil(viewport / rowH) + 1;
  const firstIndex = Math.max(0, visibleStart - overscan);
  const endIndex = Math.min(total, visibleStart + visibleCount + overscan);

  // Clamp safety: endIndex must always be >= firstIndex.
  const endIndexClamped = Math.max(firstIndex, endIndex);

  return {
    firstIndex,
    endIndex: endIndexClamped,
    topSpacerPx: firstIndex * rowH,
    bottomSpacerPx: Math.max(0, total - endIndexClamped) * rowH,
  };
}

/**
 * Inflate the window so a given `targetIndex` (e.g. the active-line ref or
 * the live-tail row) is always inside the rendered range. Used after seeking
 * to keep `scrollIntoView` reliable: the row must exist in the DOM before
 * the browser can scroll to it.
 */
export function expandWindowToIncludeIndex(
  window: VirtualWindow,
  targetIndex: number,
  rowHeightPx: number,
  totalRows: number,
  pad = 8
): VirtualWindow {
  if (targetIndex < 0 || targetIndex >= totalRows) return window;
  if (targetIndex >= window.firstIndex && targetIndex < window.endIndex) return window;

  const firstIndex = Math.max(0, Math.min(window.firstIndex, targetIndex - pad));
  const endIndex = Math.min(totalRows, Math.max(window.endIndex, targetIndex + pad + 1));
  return {
    firstIndex,
    endIndex,
    topSpacerPx: firstIndex * rowHeightPx,
    bottomSpacerPx: Math.max(0, totalRows - endIndex) * rowHeightPx,
  };
}

/**
 * Running average of observed row heights. Bounded — we only need an
 * estimate, not a precise per-row cache. New samples have decaying weight
 * (exponential moving average) so an early outlier doesn't pin the
 * estimate forever.
 */
export class RowHeightEstimator {
  private avg: number;
  /** Larger `alpha` = faster adaptation to new samples; smaller = smoother. */
  private readonly alpha: number;

  constructor(initial: number = DEFAULT_ESTIMATED_ROW_HEIGHT_PX, alpha = 0.15) {
    this.avg = Math.max(1, initial);
    this.alpha = Math.max(0.01, Math.min(1, alpha));
  }

  observe(samplePx: number): void {
    if (!Number.isFinite(samplePx) || samplePx <= 0) return;
    this.avg = this.avg + this.alpha * (samplePx - this.avg);
  }

  get current(): number {
    return this.avg;
  }
}
