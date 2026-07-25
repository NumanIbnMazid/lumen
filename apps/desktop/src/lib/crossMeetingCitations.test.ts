/**
 * LUM-0059 — tagged cross-meeting citation parsing/linkifying. The tag
 * (`S<n>`) is what routes a citation to the right meeting; these tests pin
 * the parse shapes, out-of-range safety (no dead links), and href resolution.
 */
import { describe, expect, it } from 'vitest';
import {
  type CrossMeetingSnippet,
  linkifyCrossMeetingCitations,
  parseCrossMeetingCitations,
  resolveCrossMeetingHref,
} from './crossMeetingCitations.js';

function snippet(id: string, startMs: number, endMs: number): CrossMeetingSnippet {
  return {
    meeting_id: id,
    meeting_title: `Meeting ${id}`,
    meeting_created_at: 1_700_000_000_000,
    start_ms: startMs,
    end_ms: endMs,
    text: 'snippet text',
  };
}

const SNIPPETS = [snippet('mA', 240_000, 300_000), snippet('mB', 60_000, 90_000)];

describe('parseCrossMeetingCitations', () => {
  it('parses instants and ranges with 1-based snippet tags', () => {
    const found = parseCrossMeetingCitations(
      'Launch moved. [S1 04:12] Budget ok. [S2 01:10-01:25]'
    );
    expect(found).toHaveLength(2);
    expect(found[0]).toMatchObject({ snippet: 1, startMs: 252_000, endMs: null });
    expect(found[1]).toMatchObject({ snippet: 2, startMs: 70_000, endMs: 85_000 });
  });

  it('ignores untagged and malformed citations', () => {
    expect(parseCrossMeetingCitations('Plain [04:12] and [S 04:12] and [Sx 04:12]')).toHaveLength(
      0
    );
  });
});

describe('linkifyCrossMeetingCitations', () => {
  it('turns resolvable citations into #lumen-xm links', () => {
    const out = linkifyCrossMeetingCitations('Moved. [S1 04:12]', SNIPPETS);
    expect(out).toBe('Moved. [S1 04:12](#lumen-xm-1-252000)');
  });

  it('leaves out-of-range snippet tags as plain text — never a dead link', () => {
    const out = linkifyCrossMeetingCitations('Odd. [S9 04:12]', SNIPPETS);
    expect(out).toBe('Odd. [S9 04:12]');
  });

  it('handles multiple citations without index drift', () => {
    const out = linkifyCrossMeetingCitations('[S1 04:00] then [S2 01:10]', SNIPPETS);
    expect(out).toBe('[S1 04:00](#lumen-xm-1-240000) then [S2 01:10](#lumen-xm-2-70000)');
  });
});

describe('resolveCrossMeetingHref', () => {
  it('resolves to the snippet meeting and cited moment', () => {
    expect(resolveCrossMeetingHref('#lumen-xm-2-70000', SNIPPETS)).toEqual({
      meetingId: 'mB',
      startMs: 70_000,
    });
  });

  it('returns null for unknown snippets or foreign hrefs', () => {
    expect(resolveCrossMeetingHref('#lumen-xm-9-70000', SNIPPETS)).toBeNull();
    expect(resolveCrossMeetingHref('#lumen-evidence-70000', SNIPPETS)).toBeNull();
  });
});
