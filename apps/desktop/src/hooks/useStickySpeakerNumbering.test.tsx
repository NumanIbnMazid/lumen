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
  publishSpeakerNumberingOrder,
  resetSpeakerNumberingSourceForTests,
} from '../lib/speakerNumberingSource.js';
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
    resetSpeakerNumberingSourceForTests();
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

  // LUM-0329. A view is handed the speakers on show. The hook that reads the meeting's
  // speaker list publishes the order the numbers run over, which also holds the speakers
  // the list is resting.
  it('keeps the place of a speaker the list is resting, and gives it back on its return', () => {
    publishSpeakerNumberingOrder('m1', ['a', 'b', 'c']);
    render('m1', ['a', 'b', 'c']);
    expect(latest).toEqual(['a', 'b', 'c']);

    // 'b' rests: the view is handed 'a' and 'c' only. 'c' is still third.
    publishSpeakerNumberingOrder('m1', ['a', 'b', 'c']);
    render('m1', ['a', 'c']);
    expect(latest).toEqual(['a', 'b', 'c']);

    // 'b' speaks again and is on show: the same place, not the end of the list.
    render('m1', ['a', 'b', 'c']);
    expect(latest).toEqual(['a', 'b', 'c']);
  });

  it('closes the gap when a resting speaker is hidden for good', () => {
    publishSpeakerNumberingOrder('m1', ['a', 'b', 'c']);
    render('m1', ['a', 'c']);
    expect(latest).toEqual(['a', 'b', 'c']);
    // At Stop it is no longer resting, only hidden: the published order drops it.
    publishSpeakerNumberingOrder('m1', ['a', 'c']);
    render('m1', ['a', 'c', 'c']);
    expect(latest).toEqual(['a', 'c']);
  });

  it('numbers from the published order whatever speakers the view was handed', () => {
    publishSpeakerNumberingOrder('m1', ['a', 'b', 'c']);
    // A view that was handed a part of the list must not shrink the shared order.
    render('m1', ['c']);
    expect(latest).toEqual(['a', 'b', 'c']);
    render('m1', []);
    expect(latest).toEqual(['a', 'b', 'c']);
  });

  it("folds what it is handed while nothing reads the meeting, and another meeting's order is not used", () => {
    publishSpeakerNumberingOrder('other-meeting', ['x', 'y']);
    render('m1', ['a', 'b']);
    expect(latest).toEqual(['a', 'b']);
  });

  it('a new speaker published later is appended, and a resting one before it keeps its place', () => {
    publishSpeakerNumberingOrder('m1', ['a', 'b']);
    render('m1', ['a']);
    expect(latest).toEqual(['a', 'b']);
    publishSpeakerNumberingOrder('m1', ['a', 'b', 'c']);
    render('m1', ['a', 'c']);
    expect(latest).toEqual(['a', 'b', 'c']);
  });
});
