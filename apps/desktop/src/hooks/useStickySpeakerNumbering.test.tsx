// @vitest-environment happy-dom
/**
 * Regression lock for the LUM-0055 live "Speaker N" label-churn fix. The pure
 * ordering (`stickyNumberingOrder`) is covered in speakerDisplay.test.ts; this
 * pins the HOOK's module-level behavior that was the original churn source:
 *   1. Numbering is sticky across a component unmount + remount within a meeting
 *      (per-component state used to reset it → speakers renumbered on tab-swap).
 *   2. Later snapshots that drop/reorder an id keep its established number.
 *   3. Switching meetings resets the order (numbers don't bleed across meetings).
 */
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import {
  resetStickySpeakerNumberingForTests,
  useStickySpeakerNumbering,
} from './useStickySpeakerNumbering.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let container: HTMLDivElement;
let root: Root;
let latest: string[] = [];

function Probe({ meetingId, incoming }: { meetingId: string | null; incoming: string[] }) {
  latest = useStickySpeakerNumbering(meetingId, incoming);
  return null;
}

function render(meetingId: string | null, incoming: string[]) {
  act(() => {
    root.render(<Probe meetingId={meetingId} incoming={incoming} />);
  });
}

describe('useStickySpeakerNumbering (LUM-0055 churn fix)', () => {
  beforeEach(() => {
    resetStickySpeakerNumberingForTests();
    container = document.createElement('div');
    root = createRoot(container);
    latest = [];
  });
  afterEach(() => {
    act(() => root.unmount());
  });

  it('preserves surviving order while compacting ids dropped after reconciliation', () => {
    render('m1', ['a', 'b', 'c']);
    expect(latest).toEqual(['a', 'b', 'c']);
    // 'a' has been reconciled away. Surviving order stays stable and the hole
    // compacts so transcript labels still match the visible speaker strip.
    render('m1', ['c', 'b']);
    expect(latest).toEqual(['b', 'c']);
  });

  it('survives an unmount + remount within the same meeting (module-level stickiness)', () => {
    render('m1', ['a', 'b']);
    expect(latest).toEqual(['a', 'b']);
    act(() => root.unmount());
    // A fresh mount for the SAME meeting must not reset the numbering.
    container = document.createElement('div');
    root = createRoot(container);
    render('m1', ['b', 'a']);
    expect(latest).toEqual(['a', 'b']);
  });

  it('resets the order when the meeting changes', () => {
    render('m1', ['a', 'b']);
    expect(latest).toEqual(['a', 'b']);
    render('m2', ['x', 'y']);
    expect(latest).toEqual(['x', 'y']); // no bleed of m1's ids
  });

  it('appends a genuinely new id after the existing order', () => {
    render('m1', ['a', 'b']);
    render('m1', ['a', 'b', 'c']);
    expect(latest).toEqual(['a', 'b', 'c']);
  });
});
