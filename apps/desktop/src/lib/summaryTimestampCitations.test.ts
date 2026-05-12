import { describe, expect, it } from 'vitest';
import {
  type CitationRange,
  type ParsedCitation,
  RECAP_CITATION_SEEK_OFFSET_MS,
  applyRecapCitationSeekMs,
  formatCitationRange,
  formatTimestampLabel,
  parseTimestampCitations,
  stripTimestampCitations,
} from './summaryTimestampCitations.js';

function only(parsed: ParsedCitation[]): ParsedCitation {
  expect(parsed).toHaveLength(1);
  // biome-ignore lint/style/noNonNullAssertion: length checked above
  return parsed[0]!;
}

function range(startMs: number, endMs: number | null, label: string): CitationRange {
  return { startMs, endMs, label };
}

describe('applyRecapCitationSeekMs', () => {
  it('floors then adds the recap citation seek offset', () => {
    expect(applyRecapCitationSeekMs(1000.7)).toBe(1000 + RECAP_CITATION_SEEK_OFFSET_MS);
  });

  it('clamps at zero when floored ms plus offset is still negative', () => {
    // Comfortably more negative than the offset so the assertion stays meaningful if tuned.
    expect(applyRecapCitationSeekMs(-(RECAP_CITATION_SEEK_OFFSET_MS + 500))).toBe(0);
  });

  it('produces identical output for the same input regardless of audio/echo caller', () => {
    // Pin the contract that recap → playback and recap → echo share the offset.
    // If the helper ever splits per-target, this test should be replaced with
    // two assertions against the new helpers and updated jump call sites.
    const samples = [0, 1, 999, 60_000, 3_600_000];
    for (const ms of samples) {
      expect(applyRecapCitationSeekMs(ms)).toBe(Math.max(0, Math.floor(ms)) + 1500);
    }
  });
});

describe('parseTimestampCitations — accepted shapes', () => {
  it('parses a single MM:SS instant', () => {
    const c = only(parseTimestampCitations('Decision made [01:30].'));
    expect(c.rawText).toBe('[01:30]');
    expect(c.index).toBe(14);
    expect(c.length).toBe(7);
    expect(c.ranges).toEqual([range(90_000, null, '01:30')]);
  });

  it('parses a single MM:SS-MM:SS range', () => {
    const c = only(parseTimestampCitations('Topic covered [00:24-02:17].'));
    expect(c.rawText).toBe('[00:24-02:17]');
    expect(c.ranges).toEqual([range(24_000, 137_000, '00:24-02:17')]);
  });

  it('parses multiple comma-separated ranges', () => {
    const c = only(parseTimestampCitations('See [00:24-02:17, 44:26-45:02].'));
    expect(c.ranges).toEqual([
      range(24_000, 137_000, '00:24-02:17'),
      range(44 * 60_000 + 26_000, 45 * 60_000 + 2_000, '44:26-45:02'),
    ]);
  });

  it('parses HH:MM:SS form for long meetings', () => {
    const c = only(parseTimestampCitations('Wrap-up [01:12:30-01:14:00].'));
    expect(c.ranges).toEqual([
      range((1 * 3600 + 12 * 60 + 30) * 1000, (1 * 3600 + 14 * 60 + 0) * 1000, '01:12:30-01:14:00'),
    ]);
  });

  it('parses bare MM:SS even when MM > 59 (long-meeting shorthand)', () => {
    const c = only(parseTimestampCitations('[92:14]'));
    expect(c.ranges).toEqual([range(92 * 60_000 + 14_000, null, '92:14')]);
  });

  it('allows a mix of instants and ranges inside one bracket', () => {
    const c = only(parseTimestampCitations('Recap [00:24, 02:17-03:00].'));
    expect(c.ranges).toEqual([
      range(24_000, null, '00:24'),
      range(137_000, 180_000, '02:17-03:00'),
    ]);
  });

  it('accepts a single-digit minute leading zero variant', () => {
    const c = only(parseTimestampCitations('[1:05]'));
    expect(c.ranges).toEqual([range(65_000, null, '1:05')]);
  });

  it('returns multiple citations in one string in source order', () => {
    const all = parseTimestampCitations('A point [00:10-00:20]. Another point [01:00].');
    expect(all).toHaveLength(2);
    expect(all[0]?.ranges[0]?.startMs).toBe(10_000);
    expect(all[1]?.ranges[0]?.startMs).toBe(60_000);
  });
});

describe('parseTimestampCitations — rejected shapes (left as plain text)', () => {
  it('rejects empty brackets', () => {
    expect(parseTimestampCitations('Empty []')).toEqual([]);
  });

  it('rejects `N/A`, `??:??`, `unknown` placeholders the model should NOT produce', () => {
    expect(parseTimestampCitations('[N/A]')).toEqual([]);
    expect(parseTimestampCitations('[??:??]')).toEqual([]);
    expect(parseTimestampCitations('[unknown]')).toEqual([]);
    expect(parseTimestampCitations('[various]')).toEqual([]);
  });

  it('rejects SS out of range', () => {
    expect(parseTimestampCitations('[00:60]')).toEqual([]);
    expect(parseTimestampCitations('[00:99]')).toEqual([]);
  });

  it('rejects MM > 59 in H:MM:SS form (sexagesimal stays sexagesimal)', () => {
    expect(parseTimestampCitations('[01:60:00]')).toEqual([]);
  });

  it('rejects ranges where end < start', () => {
    expect(parseTimestampCitations('[02:00-01:00]')).toEqual([]);
  });

  it('rejects ranges mixing HH:MM:SS and MM:SS halves', () => {
    expect(parseTimestampCitations('[01:00:00-02:00]')).toEqual([]);
    expect(parseTimestampCitations('[01:00-01:02:00]')).toEqual([]);
  });

  it('rejects garbled segments alongside good ones (whole citation skipped)', () => {
    expect(parseTimestampCitations('[01:00-02:00, ??]')).toEqual([]);
  });

  it('rejects malformed dash counts in a single segment', () => {
    expect(parseTimestampCitations('[01-02-03]')).toEqual([]);
  });

  it('skips a bracket that spans a newline (citations are single-line)', () => {
    expect(parseTimestampCitations('[01:00\n-02:00]')).toEqual([]);
  });

  it('does not strip a `[link][label]` markdown reference shape', () => {
    expect(parseTimestampCitations('[some text][other]')).toEqual([]);
  });
});

describe('parseTimestampCitations — placement metadata', () => {
  it('reports index + length precisely so ProseMirror can decorate after the bracket', () => {
    const input = 'Bullet [00:24-02:17, 44:26-45:02].';
    const c = only(parseTimestampCitations(input));
    expect(input.slice(c.index, c.index + c.length)).toBe(c.rawText);
    expect(c.index).toBe(input.indexOf('['));
    expect(c.length).toBe('[00:24-02:17, 44:26-45:02]'.length);
  });

  it('handles a string starting with a citation', () => {
    const c = only(parseTimestampCitations('[00:00-00:30] intro'));
    expect(c.index).toBe(0);
  });

  it('handles a string ending with a citation', () => {
    const input = 'context [10:00]';
    const c = only(parseTimestampCitations(input));
    expect(c.index).toBe(input.length - '[10:00]'.length);
  });
});

describe('parseTimestampCitations — defensive inputs', () => {
  it('returns [] for empty / non-string input', () => {
    expect(parseTimestampCitations('')).toEqual([]);
    expect(parseTimestampCitations(null as unknown as string)).toEqual([]);
    expect(parseTimestampCitations(undefined as unknown as string)).toEqual([]);
  });

  it('returns [] when no brackets are present at all', () => {
    expect(parseTimestampCitations('plain prose with no timestamps')).toEqual([]);
  });
});

describe('formatTimestampLabel', () => {
  it('formats below one hour as MM:SS', () => {
    expect(formatTimestampLabel(0)).toBe('00:00');
    expect(formatTimestampLabel(65_000)).toBe('01:05');
    expect(formatTimestampLabel(59 * 60_000 + 59_000)).toBe('59:59');
  });

  it('formats at and above one hour as H:MM:SS', () => {
    expect(formatTimestampLabel(60 * 60_000)).toBe('1:00:00');
    expect(formatTimestampLabel(2 * 3600_000 + 5 * 60_000 + 7_000)).toBe('2:05:07');
  });

  it('clamps invalid / negative input to 00:00', () => {
    expect(formatTimestampLabel(-1)).toBe('00:00');
    expect(formatTimestampLabel(Number.NaN)).toBe('00:00');
    expect(formatTimestampLabel(Number.POSITIVE_INFINITY)).toBe('00:00');
  });
});

describe('stripTimestampCitations', () => {
  it('removes a single inline citation along with its leading space', () => {
    expect(stripTimestampCitations('- Plan cutover [04:35-07:27].')).toBe('- Plan cutover.');
  });

  it('removes multiple ranges from one bullet', () => {
    expect(
      stripTimestampCitations('- Clarify API documentation access [00:24-02:17, 44:26-45:02].')
    ).toBe('- Clarify API documentation access.');
  });

  it('removes multiple citations across a paragraph', () => {
    const before = 'First point [00:10]. Second point [01:00-01:20]. Third point.';
    expect(stripTimestampCitations(before)).toBe('First point. Second point. Third point.');
  });

  it('leaves invalid bracketed text untouched', () => {
    const before = '- Unsupported [N/A] item — see [link][ref] for more.';
    expect(stripTimestampCitations(before)).toBe(before);
  });

  it('does not eat a non-space character that precedes a valid citation', () => {
    // The LLM is told to put a space before `[`; if it forgot, only the
    // bracket itself is removed and no surrounding text is harmed.
    expect(stripTimestampCitations('Plan[00:30].')).toBe('Plan.');
  });

  it('preserves newlines / paragraph breaks between bullets', () => {
    const before = '- A [00:10].\n- B [00:30-00:40].\n- C generalises.';
    expect(stripTimestampCitations(before)).toBe('- A.\n- B.\n- C generalises.');
  });

  it('is a no-op for text without citations', () => {
    const before = '- Plain bullet.\n- Another plain bullet.';
    expect(stripTimestampCitations(before)).toBe(before);
  });

  it('handles citations at the very start of the text', () => {
    expect(stripTimestampCitations('[00:30] kicks off')).toBe(' kicks off');
  });

  it('handles citations at the very end of the text', () => {
    expect(stripTimestampCitations('Final point [02:00-03:00]')).toBe('Final point');
  });

  it('returns the original input for empty / non-string defensive inputs', () => {
    expect(stripTimestampCitations('')).toBe('');
    expect(stripTimestampCitations(null as unknown as string)).toBe(null);
    expect(stripTimestampCitations(undefined as unknown as string)).toBe(undefined);
  });
});

describe('formatCitationRange', () => {
  it('formats an instant as a single time', () => {
    expect(formatCitationRange({ startMs: 30_000, endMs: null, label: '00:30' })).toBe('00:30');
  });

  it('formats a range as start-end and re-pads single-digit minutes', () => {
    expect(formatCitationRange({ startMs: 65_000, endMs: 130_000, label: '1:05-2:10' })).toBe(
      '01:05-02:10'
    );
  });

  it('formats a >1 hour range with hours', () => {
    expect(
      formatCitationRange({
        startMs: 3600_000,
        endMs: 3600_000 + 30_000,
        label: '60:00-60:30',
      })
    ).toBe('1:00:00-1:00:30');
  });
});
