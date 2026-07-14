import { describe, expect, it } from 'vitest';
import { NOTE_ANCHOR_NONE, resolveNoteAnchorMs } from './noteAnchor.js';

describe('resolveNoteAnchorMs', () => {
  it('anchors a live note to the current recording offset', () => {
    expect(resolveNoteAnchorMs(true, 42_000)).toBe(42_000);
  });

  it('floors fractional live offsets to whole milliseconds', () => {
    expect(resolveNoteAnchorMs(true, 1234.9)).toBe(1234);
  });

  it('anchors the very first live moment to 0', () => {
    expect(resolveNoteAnchorMs(true, 0)).toBe(0);
  });

  it('never stamps a completed-session note with wall-clock time', () => {
    // The bug: Date.now() (~1.7e12) was stored as a recording offset.
    const wallClock = 1_752_400_000_000;
    expect(resolveNoteAnchorMs(false, wallClock)).toBe(NOTE_ANCHOR_NONE);
    expect(resolveNoteAnchorMs(false, 0)).toBe(NOTE_ANCHOR_NONE);
  });

  it('degrades a non-finite or negative live offset to the no-anchor sentinel', () => {
    expect(resolveNoteAnchorMs(true, Number.NaN)).toBe(NOTE_ANCHOR_NONE);
    expect(resolveNoteAnchorMs(true, Number.POSITIVE_INFINITY)).toBe(NOTE_ANCHOR_NONE);
    expect(resolveNoteAnchorMs(true, -5)).toBe(NOTE_ANCHOR_NONE);
  });
});
