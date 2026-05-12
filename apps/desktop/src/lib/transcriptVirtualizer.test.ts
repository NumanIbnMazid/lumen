import { describe, expect, it } from 'vitest';
import {
  DEFAULT_ESTIMATED_ROW_HEIGHT_PX,
  ROW_HEIGHT_ESTIMATOR_MAX_OBSERVATIONS,
  RowHeightEstimator,
  TRANSCRIPT_INTER_ROW_GAP_PX,
  VIRTUALIZATION_THRESHOLD_ROWS,
  computeVirtualWindow,
  computeVirtualWindowFromHeights,
  expandWindowToIncludeIndex,
  expandWindowToIncludeIndexWithHeights,
  scrollTopToCenterRowIndex,
} from './transcriptVirtualizer.js';

function contentOffsetBeforeRow(heights: number[], rowIndex: number): number {
  const g = TRANSCRIPT_INTER_ROW_GAP_PX;
  const totalRows = heights.length;
  const raw = Math.max(0, Math.floor(rowIndex));
  const idx = Math.min(raw, totalRows);
  let y = 0;
  for (let i = 0; i < idx; i++) {
    y += heights[i] ?? 0;
    if (i < totalRows - 1) y += g;
  }
  return y;
}

function totalContentHeight(heights: number[]): number {
  const g = TRANSCRIPT_INTER_ROW_GAP_PX;
  let y = 0;
  for (let i = 0; i < heights.length; i++) {
    y += heights[i] ?? 0;
    if (i < heights.length - 1) y += g;
  }
  return y;
}

describe('computeVirtualWindow', () => {
  it('returns an empty window for zero rows', () => {
    expect(computeVirtualWindow({ totalRows: 0, scrollTopPx: 0, viewportPx: 600 })).toEqual({
      firstIndex: 0,
      endIndex: 0,
      topSpacerPx: 0,
      bottomSpacerPx: 0,
    });
  });

  it('renders the head of the list when scrolled to the top', () => {
    const w = computeVirtualWindow({
      totalRows: 2000,
      scrollTopPx: 0,
      viewportPx: 600,
      estimatedRowHeightPx: 50,
      overscanRows: 4,
    });
    expect(w.firstIndex).toBe(0);
    expect(w.endIndex).toBeGreaterThan(0);
    expect(w.endIndex).toBeLessThan(2000);
    expect(w.topSpacerPx).toBe(0);
    expect(w.bottomSpacerPx).toBeGreaterThan(0);
  });

  it('renders the tail of the list when scrolled to the bottom', () => {
    const rowH = 50;
    const total = 2000;
    const viewport = 600;
    const gap = TRANSCRIPT_INTER_ROW_GAP_PX;
    const totalHeight = total * rowH + (total - 1) * gap;
    const scroll = totalHeight - viewport;

    const w = computeVirtualWindow({
      totalRows: total,
      scrollTopPx: scroll,
      viewportPx: viewport,
      estimatedRowHeightPx: rowH,
      overscanRows: 4,
    });

    expect(w.endIndex).toBe(total);
    expect(w.bottomSpacerPx).toBe(0);
    expect(w.firstIndex).toBeGreaterThan(0);
  });

  it('keeps a middle slice within bounds and produces consistent spacer math', () => {
    const rowH = 60;
    const total = 5000;
    const viewport = 720;
    const gap = TRANSCRIPT_INTER_ROW_GAP_PX;
    const pitch = rowH + gap;
    const scroll = Math.floor(2500 * pitch);

    const w = computeVirtualWindow({
      totalRows: total,
      scrollTopPx: scroll,
      viewportPx: viewport,
      estimatedRowHeightPx: rowH,
      overscanRows: 8,
    });

    expect(w.firstIndex).toBeGreaterThan(2000);
    expect(w.endIndex).toBeLessThan(3500);
    // Rendered range is non-empty.
    expect(w.endIndex).toBeGreaterThan(w.firstIndex);
    const totalH = total * rowH + (total - 1) * gap;
    const sliceH =
      (w.endIndex - w.firstIndex) * rowH + Math.max(0, w.endIndex - w.firstIndex - 1) * gap;
    expect(w.topSpacerPx + sliceH + w.bottomSpacerPx).toBe(totalH);
  });

  it('honors overscan rows on each side', () => {
    const rowH = 50;
    const gap = TRANSCRIPT_INTER_ROW_GAP_PX;
    const pitch = rowH + gap;
    const w = computeVirtualWindow({
      totalRows: 1000,
      scrollTopPx: 100 * pitch,
      viewportPx: 500,
      estimatedRowHeightPx: rowH,
      overscanRows: 20,
    });
    expect(w.firstIndex).toBe(80);
    expect(w.endIndex).toBeGreaterThanOrEqual(130);
  });

  it('falls back to the default row height when none is supplied', () => {
    const w = computeVirtualWindow({ totalRows: 100, scrollTopPx: 0, viewportPx: 600 });
    // No throw, and we get something in range.
    expect(w.firstIndex).toBe(0);
    expect(w.endIndex).toBeGreaterThan(0);
    expect(DEFAULT_ESTIMATED_ROW_HEIGHT_PX).toBeGreaterThan(0);
  });

  it('VIRTUALIZATION_THRESHOLD_ROWS is a sensible positive integer', () => {
    expect(Number.isInteger(VIRTUALIZATION_THRESHOLD_ROWS)).toBe(true);
    expect(VIRTUALIZATION_THRESHOLD_ROWS).toBeGreaterThan(0);
  });
});

describe('expandWindowToIncludeIndex', () => {
  it('returns the window unchanged when target is already inside', () => {
    const w = { firstIndex: 100, endIndex: 200, topSpacerPx: 5000, bottomSpacerPx: 10000 };
    const same = expandWindowToIncludeIndex(w, 150, 50, 1000);
    expect(same).toEqual(w);
  });

  it('expands forward when target is past the end', () => {
    const w = { firstIndex: 100, endIndex: 200, topSpacerPx: 5000, bottomSpacerPx: 40000 };
    const expanded = expandWindowToIncludeIndex(w, 500, 50, 1000, 5);
    const gap = TRANSCRIPT_INTER_ROW_GAP_PX;
    const totalH = 1000 * 50 + 999 * gap;
    expect(expanded.firstIndex).toBe(100);
    expect(expanded.endIndex).toBeGreaterThanOrEqual(506);
    let yBeforeEnd = 0;
    for (let i = 0; i < expanded.endIndex; i++) {
      yBeforeEnd += 50;
      if (i < 999) yBeforeEnd += gap;
    }
    expect(expanded.bottomSpacerPx).toBe(totalH - yBeforeEnd);
  });

  it('expands backward when target is before the start', () => {
    const w = { firstIndex: 400, endIndex: 500, topSpacerPx: 20000, bottomSpacerPx: 25000 };
    const expanded = expandWindowToIncludeIndex(w, 10, 50, 1000, 5);
    const gap = TRANSCRIPT_INTER_ROW_GAP_PX;
    expect(expanded.firstIndex).toBeLessThanOrEqual(5);
    expect(expanded.endIndex).toBe(500);
    expect(expanded.topSpacerPx).toBe(expanded.firstIndex * 50 + expanded.firstIndex * gap);
  });

  it('clamps to valid bounds when target is out of range', () => {
    const w = { firstIndex: 0, endIndex: 50, topSpacerPx: 0, bottomSpacerPx: 47500 };
    expect(expandWindowToIncludeIndex(w, -5, 50, 1000)).toEqual(w);
    expect(expandWindowToIncludeIndex(w, 1000, 50, 1000)).toEqual(w);
  });
});

describe('RowHeightEstimator', () => {
  it('starts at the seeded value', () => {
    const est = new RowHeightEstimator(56);
    expect(est.current).toBe(56);
  });

  it('moves toward observed samples without overshooting in one step', () => {
    const est = new RowHeightEstimator(50, 0.5);
    est.observe(100);
    expect(est.current).toBeGreaterThan(50);
    expect(est.current).toBeLessThan(100);
  });

  it('ignores non-positive samples', () => {
    const est = new RowHeightEstimator(50, 0.5);
    est.observe(0);
    est.observe(-10);
    est.observe(Number.NaN);
    expect(est.current).toBe(50);
  });

  it('converges toward a stable sample value over many observations', () => {
    const est = new RowHeightEstimator(50, 0.3);
    for (let i = 0; i < 50; i++) est.observe(120);
    expect(est.current).toBeGreaterThan(118);
    expect(est.current).toBeLessThan(122);
  });

  it('freezes after the maximum number of observations', () => {
    const est = new RowHeightEstimator(50, 0.5, 4);
    est.observe(100);
    est.observe(100);
    est.observe(100);
    est.observe(100);
    expect(est.isFrozen).toBe(true);
    const before = est.current;
    est.observe(1000);
    est.observe(1000);
    expect(est.current).toBe(before);
  });

  it('exports a positive default cap so unbounded drift is impossible', () => {
    expect(ROW_HEIGHT_ESTIMATOR_MAX_OBSERVATIONS).toBeGreaterThan(0);
    const est = new RowHeightEstimator();
    for (let i = 0; i < ROW_HEIGHT_ESTIMATOR_MAX_OBSERVATIONS + 5; i++) {
      est.observe(200);
    }
    expect(est.isFrozen).toBe(true);
  });

  it('reports rounded integer pixel values to keep spacer math stable', () => {
    const est = new RowHeightEstimator(50, 1);
    est.observe(73.6);
    expect(Number.isInteger(est.current)).toBe(true);
    expect(est.current).toBe(74);
  });
});

describe('computeVirtualWindowFromHeights', () => {
  it('returns an empty window for zero rows', () => {
    const w = computeVirtualWindowFromHeights({
      totalRows: 0,
      scrollTopPx: 0,
      viewportPx: 600,
      getRowHeight: () => 50,
    });
    expect(w).toEqual({ firstIndex: 0, endIndex: 0, topSpacerPx: 0, bottomSpacerPx: 0 });
  });

  it('uses real per-row heights to size top and bottom spacers exactly', () => {
    const heights = [40, 60, 80, 40, 60, 80, 40, 60, 80, 40];
    const w = computeVirtualWindowFromHeights({
      totalRows: heights.length,
      scrollTopPx: 100,
      viewportPx: 100,
      getRowHeight: (i) => heights[i] ?? 50,
      overscanRows: 0,
    });
    expect(w.firstIndex).toBe(1);
    expect(w.endIndex).toBeGreaterThan(w.firstIndex);
    expect(w.topSpacerPx).toBe(40 + TRANSCRIPT_INTER_ROW_GAP_PX);
    const totalH = totalContentHeight(heights);
    const mid =
      contentOffsetBeforeRow(heights, w.endIndex) - contentOffsetBeforeRow(heights, w.firstIndex);
    expect(w.topSpacerPx + mid + w.bottomSpacerPx).toBe(totalH);
  });

  it('handles tall rows that exceed the viewport in a single line', () => {
    const heights = [400, 400, 400, 400];
    const w = computeVirtualWindowFromHeights({
      totalRows: heights.length,
      scrollTopPx: 800,
      viewportPx: 300,
      getRowHeight: (i) => heights[i] ?? 0,
      overscanRows: 0,
    });
    expect(w.firstIndex).toBe(1);
    expect(w.topSpacerPx).toBe(400 + TRANSCRIPT_INTER_ROW_GAP_PX);
  });

  it('falls back gracefully when getRowHeight returns 0 or negative', () => {
    const w = computeVirtualWindowFromHeights({
      totalRows: 5,
      scrollTopPx: 0,
      viewportPx: 200,
      getRowHeight: () => 0,
      overscanRows: 1,
    });
    // Heights are clamped to >= 1, so we still get a sensible window.
    expect(w.firstIndex).toBeGreaterThanOrEqual(0);
    expect(w.endIndex).toBeLessThanOrEqual(5);
    expect(w.endIndex).toBeGreaterThan(w.firstIndex);
  });
});

describe('expandWindowToIncludeIndexWithHeights', () => {
  it('expands forward using cumulative real heights', () => {
    const heights = [40, 60, 80, 40, 60, 80, 40, 60, 80, 40, 60, 80];
    const total = heights.length;
    const w = { firstIndex: 1, endIndex: 4, topSpacerPx: 40, bottomSpacerPx: 360 };
    const expanded = expandWindowToIncludeIndexWithHeights(w, 10, (i) => heights[i] ?? 0, total, 2);
    expect(expanded.endIndex).toBeGreaterThanOrEqual(11);
    const totalH = totalContentHeight(heights);
    expect(expanded.bottomSpacerPx).toBe(
      totalH - contentOffsetBeforeRow(heights, expanded.endIndex)
    );
  });

  it('returns the same window when target is already inside', () => {
    const w = { firstIndex: 100, endIndex: 200, topSpacerPx: 5000, bottomSpacerPx: 10000 };
    const same = expandWindowToIncludeIndexWithHeights(w, 150, () => 50, 1000);
    expect(same).toEqual(w);
  });
});

describe('scrollTopToCenterRowIndex', () => {
  it('returns 0 for empty list', () => {
    expect(scrollTopToCenterRowIndex(0, 0, 400, () => 50)).toBe(0);
  });

  it('centers a middle row with uniform height', () => {
    const h = 40;
    const getRowHeight = () => h;
    const total = 10;
    const viewport = 200;
    const idx = 5;
    const gap = TRANSCRIPT_INTER_ROW_GAP_PX;
    const before = idx * h + idx * gap;
    const expected = before - viewport / 2 + h / 2;
    expect(scrollTopToCenterRowIndex(idx, total, viewport, getRowHeight)).toBe(expected);
  });

  it('clamps to max scroll when centering the last row', () => {
    const getRowHeight = () => 10;
    const total = 20;
    const viewport = 100;
    const gap = TRANSCRIPT_INTER_ROW_GAP_PX;
    const totalH = total * 10 + (total - 1) * gap;
    const maxScroll = Math.max(0, totalH - viewport);
    expect(scrollTopToCenterRowIndex(19, total, viewport, getRowHeight)).toBe(maxScroll);
  });
});
