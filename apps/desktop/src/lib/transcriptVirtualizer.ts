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

/**
 * Vertical gap (px) between adjacent sentence rows in `LiveTranscript`’s
 * scroll body (`space-y-3` ≈ 0.75rem). Cumulative scroll math must include it
 * or deep seeks land tens of thousands of px short on long sessions.
 */
export const TRANSCRIPT_INTER_ROW_GAP_PX = 12;

function yOffsetBeforeRow(
  getRowHeight: (index: number) => number,
  rowIndex: number,
  totalRows: number,
  gap: number
): number {
  const raw = Math.max(0, Math.floor(rowIndex));
  const idx = Math.min(raw, totalRows);
  let y = 0;
  for (let i = 0; i < idx; i++) {
    y += Math.max(1, getRowHeight(i));
    if (i < totalRows - 1) y += gap;
  }
  return y;
}

function totalStackHeight(
  totalRows: number,
  getRowHeight: (index: number) => number,
  gap: number
): number {
  let y = 0;
  for (let i = 0; i < totalRows; i++) {
    y += Math.max(1, getRowHeight(i));
    if (i < totalRows - 1) y += gap;
  }
  return y;
}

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
  const gap = TRANSCRIPT_INTER_ROW_GAP_PX;
  const pitch = rowH + gap;

  if (total === 0) {
    return { firstIndex: 0, endIndex: 0, topSpacerPx: 0, bottomSpacerPx: 0 };
  }

  const visibleStart = Math.floor(scroll / pitch);
  const visibleCount = Math.ceil(viewport / rowH) + 1;
  const firstIndex = Math.max(0, visibleStart - overscan);
  const endIndex = Math.min(total, visibleStart + visibleCount + overscan);

  // Clamp safety: endIndex must always be >= firstIndex.
  const endIndexClamped = Math.max(firstIndex, endIndex);

  return {
    firstIndex,
    endIndex: endIndexClamped,
    topSpacerPx: firstIndex * pitch,
    bottomSpacerPx: Math.max(0, total - endIndexClamped) * pitch,
  };
}

/**
 * Variant that uses per-row heights instead of a single uniform estimate.
 *
 * For each row index, `getRowHeight(i)` returns the row's measured height in
 * pixels (or a sensible fallback for unmeasured rows). Spacers are computed
 * from cumulative real heights for rows outside the rendered slice, so the
 * scroll bar position and `scrollHeight` reflect actual layout — the user
 * does not feel the virtualizer "drifting" as different-height rows render
 * into and out of view.
 *
 * Complexity is O(totalRows) per call: the algorithm walks the full row list
 * twice (once to find the visible range, once to sum tail heights). For our
 * use case — a few thousand sentences and at most ~60 scroll events per
 * second — this stays well under a millisecond per call, so the simpler
 * straight-walk is preferred over a prefix-sum cache that would have to be
 * invalidated whenever a row height changes.
 */
export interface ComputeWindowFromHeightsInput {
  totalRows: number;
  scrollTopPx: number;
  viewportPx: number;
  /** Measured height (px) of row `index`, or a fallback if unmeasured. */
  getRowHeight: (index: number) => number;
  overscanRows?: number;
}

export function computeVirtualWindowFromHeights(
  input: ComputeWindowFromHeightsInput
): VirtualWindow {
  const total = Math.max(0, Math.floor(input.totalRows));
  const overscan = Math.max(0, Math.floor(input.overscanRows ?? 12));
  const gap = TRANSCRIPT_INTER_ROW_GAP_PX;
  if (total === 0) {
    return { firstIndex: 0, endIndex: 0, topSpacerPx: 0, bottomSpacerPx: 0 };
  }

  const scrollTop = Math.max(0, input.scrollTopPx);
  const viewport = Math.max(0, input.viewportPx);

  let visibleStart = 0;
  let yAccum = 0;
  for (let i = 0; i < total; i++) {
    const h = Math.max(1, input.getRowHeight(i));
    if (yAccum + h > scrollTop) {
      visibleStart = i;
      break;
    }
    yAccum += h;
    if (i < total - 1) yAccum += gap;
    visibleStart = i + 1;
  }
  if (visibleStart >= total) visibleStart = total - 1;

  let visibleEnd = total;
  let viewportY = 0;
  for (let i = visibleStart; i < total; i++) {
    viewportY += Math.max(1, input.getRowHeight(i));
    if (viewportY >= viewport) {
      visibleEnd = i + 1;
      break;
    }
    if (i < total - 1) viewportY += gap;
  }

  const firstIndex = Math.max(0, visibleStart - overscan);
  const endIndex = Math.min(total, Math.max(firstIndex, visibleEnd + overscan));

  const totalH = totalStackHeight(total, input.getRowHeight, gap);
  const topSpacerPx = yOffsetBeforeRow(input.getRowHeight, firstIndex, total, gap);
  const bottomSpacerPx = Math.max(
    0,
    totalH - yOffsetBeforeRow(input.getRowHeight, endIndex, total, gap)
  );

  return { firstIndex, endIndex, topSpacerPx, bottomSpacerPx };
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
  const gap = TRANSCRIPT_INTER_ROW_GAP_PX;
  const getRowHeight = (_i: number) => rowHeightPx;
  const totalH = totalStackHeight(totalRows, getRowHeight, gap);
  const topSpacerPx = yOffsetBeforeRow(getRowHeight, firstIndex, totalRows, gap);
  const bottomSpacerPx = Math.max(
    0,
    totalH - yOffsetBeforeRow(getRowHeight, endIndex, totalRows, gap)
  );

  return {
    firstIndex,
    endIndex,
    topSpacerPx,
    bottomSpacerPx,
  };
}

/**
 * Per-row heights variant of [`expandWindowToIncludeIndex`]. Spacers are
 * recomputed from the cumulative real heights of unrendered rows so they
 * stay consistent with [`computeVirtualWindowFromHeights`].
 */

/**
 * Scroll offset that vertically centers `targetIndex` in a viewport of
 * `viewportPx`, using the same per-row heights as the transcript virtualizer.
 * Callers should assign this to the scroll container’s `scrollTop` **and**
 * mirror it into any React state that drives `scrollTopPx` — otherwise the
 * next render recomputes the virtual window from `scrollTop === 0` and clips
 * the highlighted row back out of the DOM.
 */
export function scrollTopToCenterRowIndex(
  targetIndex: number,
  totalRows: number,
  viewportPx: number,
  getRowHeight: (index: number) => number
): number {
  if (totalRows <= 0 || viewportPx <= 0) return 0;
  const gap = TRANSCRIPT_INTER_ROW_GAP_PX;
  const idx = Math.max(0, Math.min(Math.floor(targetIndex), totalRows - 1));
  const before = yOffsetBeforeRow(getRowHeight, idx, totalRows, gap);
  const totalH = totalStackHeight(totalRows, getRowHeight, gap);
  const rowH = Math.max(1, getRowHeight(idx));
  const ideal = before - viewportPx / 2 + rowH / 2;
  const maxScroll = Math.max(0, totalH - viewportPx);
  return Math.max(0, Math.min(ideal, maxScroll));
}

export function expandWindowToIncludeIndexWithHeights(
  window: VirtualWindow,
  targetIndex: number,
  getRowHeight: (index: number) => number,
  totalRows: number,
  pad = 8
): VirtualWindow {
  if (targetIndex < 0 || targetIndex >= totalRows) return window;
  if (targetIndex >= window.firstIndex && targetIndex < window.endIndex) return window;

  const firstIndex = Math.max(0, Math.min(window.firstIndex, targetIndex - pad));
  const endIndex = Math.min(totalRows, Math.max(window.endIndex, targetIndex + pad + 1));
  const gap = TRANSCRIPT_INTER_ROW_GAP_PX;
  const totalH = totalStackHeight(totalRows, getRowHeight, gap);
  const topSpacerPx = yOffsetBeforeRow(getRowHeight, firstIndex, totalRows, gap);
  const bottomSpacerPx = Math.max(
    0,
    totalH - yOffsetBeforeRow(getRowHeight, endIndex, totalRows, gap)
  );

  return { firstIndex, endIndex, topSpacerPx, bottomSpacerPx };
}

/**
 * Maximum samples consumed by [`RowHeightEstimator`]. Once the estimator has
 * absorbed this many observations it freezes; further calls to `observe` are
 * no-ops.
 *
 * Why this matters for UX: spacer heights are computed as
 * `firstIndex * estimator.current` — if the estimator continues to drift as
 * the user scrolls (different rows have different heights), every render
 * subtly moves the rendered slice relative to `scrollTop`. The user perceives
 * that as scroll lag, sudden jumps, or "auto-scrolls backwards" (the case
 * when the estimate grows). Freezing after a small number of samples gives
 * us a stable virtual coordinate system at the cost of <1 viewport of
 * imprecision in the scroll-bar thumb position over very long sessions.
 */
export const ROW_HEIGHT_ESTIMATOR_MAX_OBSERVATIONS = 48;

/**
 * Running average of observed row heights. New samples have decaying weight
 * (exponential moving average) so an early outlier doesn't pin the estimate
 * forever, and the estimator **freezes** after
 * `ROW_HEIGHT_ESTIMATOR_MAX_OBSERVATIONS` samples (see comment above for the
 * UX reasoning).
 *
 * The estimate is also rounded to the nearest integer pixel: sub-pixel jitter
 * in `Math.round(estimate)` produces no observable benefit and would otherwise
 * shift spacer math by fractional pixels on every render.
 */
export class RowHeightEstimator {
  private avg: number;
  /** Larger `alpha` = faster adaptation to new samples; smaller = smoother. */
  private readonly alpha: number;
  private observations = 0;
  private readonly maxObservations: number;

  constructor(
    initial: number = DEFAULT_ESTIMATED_ROW_HEIGHT_PX,
    alpha = 0.15,
    maxObservations: number = ROW_HEIGHT_ESTIMATOR_MAX_OBSERVATIONS
  ) {
    this.avg = Math.max(1, initial);
    this.alpha = Math.max(0.01, Math.min(1, alpha));
    this.maxObservations = Math.max(1, Math.floor(maxObservations));
  }

  observe(samplePx: number): void {
    if (this.observations >= this.maxObservations) return;
    if (!Number.isFinite(samplePx) || samplePx <= 0) return;
    this.avg = this.avg + this.alpha * (samplePx - this.avg);
    this.observations++;
  }

  /** Read the current estimate, rounded to the nearest integer pixel. */
  get current(): number {
    return Math.max(1, Math.round(this.avg));
  }

  /** `true` once the estimator has consumed its full sample budget. */
  get isFrozen(): boolean {
    return this.observations >= this.maxObservations;
  }
}
