import { describe, expect, it } from 'vitest';
import { parseTimestampCitations } from '../summaryTimestampCitations.js';
import { describeCitationCluster } from './summaryCitationBadges.js';

function clusterFor(text: string) {
  const cites = parseTimestampCitations(text);
  expect(cites).toHaveLength(1);
  // biome-ignore lint/style/noNonNullAssertion: length checked above
  return describeCitationCluster(cites[0]!);
}

describe('describeCitationCluster — single range', () => {
  it('produces one pill for a single instant', () => {
    const c = clusterFor('Decision made [00:30].');
    expect(c.rawText).toBe('[00:30]');
    expect(c.pills).toHaveLength(1);
    expect(c.pills[0]?.label).toBe('00:30');
    expect(c.pills[0]?.startMs).toBe(30_000);
    expect(c.pills[0]?.rangeLabel).toBe('00:30');
  });

  it('produces one pill for a single range', () => {
    const c = clusterFor('Topic covered [00:24-02:17].');
    expect(c.pills).toHaveLength(1);
    expect(c.pills[0]?.label).toBe('00:24-02:17');
    expect(c.pills[0]?.startMs).toBe(24_000);
  });

  it('upgrades to H:MM:SS labelling for long meetings', () => {
    const c = clusterFor('Wrap-up [01:12:30-01:14:00].');
    expect(c.pills[0]?.label).toBe('1:12:30-1:14:00');
    expect(c.pills[0]?.startMs).toBe((1 * 3600 + 12 * 60 + 30) * 1000);
  });
});

describe('describeCitationCluster — multi-range citations', () => {
  it('emits one pill per range, in source order', () => {
    const c = clusterFor('See [00:24-02:17, 44:26-45:02, 47:52-48:01].');
    expect(c.pills).toHaveLength(3);
    expect(c.pills.map((p) => p.label)).toEqual(['00:24-02:17', '44:26-45:02', '47:52-48:01']);
    expect(c.pills.map((p) => p.startMs)).toEqual([
      24_000,
      44 * 60_000 + 26_000,
      47 * 60_000 + 52_000,
    ]);
  });

  it('mixes instants and ranges into individually clickable pills', () => {
    const c = clusterFor('Recap [44:36, 46:44-46:49, 47:52-48:01].');
    expect(c.pills).toHaveLength(3);
    expect(c.pills.map((p) => p.label)).toEqual(['44:36', '46:44-46:49', '47:52-48:01']);
    // Each pill carries its own start time — clicking pill 2 must jump to 46:44, not 44:36.
    expect(c.pills[0]?.startMs).toBe(44 * 60_000 + 36_000);
    expect(c.pills[1]?.startMs).toBe(46 * 60_000 + 44_000);
    expect(c.pills[2]?.startMs).toBe(47 * 60_000 + 52_000);
  });

  it("preserves the model's original `range.label` for accessibility", () => {
    // The pill `label` is the formatter's normalised view, but
    // `rangeLabel` should mirror exactly what the model produced so the
    // aria-label / title reads back the citation verbatim.
    const c = clusterFor('[1:05-2:10]');
    expect(c.pills[0]?.label).toBe('01:05-02:10');
    expect(c.pills[0]?.rangeLabel).toBe('1:05-2:10');
  });
});
