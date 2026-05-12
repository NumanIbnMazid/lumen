import { describe, expect, it } from 'vitest';
import { detectEditedLines, formatRelativeEditedAt } from './summaryEditDetection.js';

describe('detectEditedLines', () => {
  it('returns no edits when current matches original verbatim', () => {
    const orig = '- Item one [00:10].\n- Item two [00:30-00:45].';
    const r = detectEditedLines(orig, orig);
    expect(r.hasEdits).toBe(false);
    expect(r.editedLines.size).toBe(0);
  });

  it('treats added lines as edited', () => {
    const orig = '- Item one [00:10].';
    const cur = '- Item one [00:10].\n- New thought I had.';
    const r = detectEditedLines(cur, orig);
    expect(r.hasEdits).toBe(true);
    expect(r.editedLines.has('- New thought I had.')).toBe(true);
    expect(r.editedLines.has('- Item one [00:10].')).toBe(false);
  });

  it('treats a typo fix as edited', () => {
    const orig = '- Plan cutover acros environments [04:35-07:27].';
    const cur = '- Plan cutover across environments [04:35-07:27].';
    const r = detectEditedLines(cur, orig);
    expect(r.editedLines.has('- Plan cutover across environments [04:35-07:27].')).toBe(true);
  });

  it('treats citation removal as edited', () => {
    const orig = '- Item one [00:10].';
    const cur = '- Item one.';
    const r = detectEditedLines(cur, orig);
    expect(r.editedLines.has('- Item one.')).toBe(true);
  });

  it('ignores reorder when both lines are still present', () => {
    const orig = '- A\n- B';
    const cur = '- B\n- A';
    const r = detectEditedLines(cur, orig);
    expect(r.hasEdits).toBe(false);
  });

  it('drops blank-only differences (trailing newlines etc.)', () => {
    const orig = '- One\n\n- Two\n';
    const cur = '- One\n- Two';
    const r = detectEditedLines(cur, orig);
    expect(r.hasEdits).toBe(false);
  });

  it('normalises CRLF without affecting equality', () => {
    const orig = '- Line A\n- Line B';
    const cur = '- Line A\r\n- Line B';
    const r = detectEditedLines(cur, orig);
    expect(r.hasEdits).toBe(false);
  });

  it('treats every line as edited when originalContent is null/empty', () => {
    const cur = '- Hand-authored note\n- Another note';
    expect(detectEditedLines(cur, null).editedLines.size).toBe(2);
    expect(detectEditedLines(cur, '').editedLines.size).toBe(2);
    expect(detectEditedLines(cur, undefined).editedLines.size).toBe(2);
  });

  it('treats every line as unedited when current is null/empty', () => {
    expect(detectEditedLines('', '- something').editedLines.size).toBe(0);
    expect(detectEditedLines(null, '- something').editedLines.size).toBe(0);
  });

  it('is exact on indent / whitespace beyond outer trim', () => {
    // Inner whitespace counts; one extra space inside the line is "edited".
    const orig = '- Item  with  two  spaces';
    const cur = '- Item   with  two  spaces';
    const r = detectEditedLines(cur, orig);
    expect(r.hasEdits).toBe(true);
  });
});

describe('formatRelativeEditedAt', () => {
  const T = 1_700_000_000_000;

  it('returns empty string for null / NaN / Infinity', () => {
    expect(formatRelativeEditedAt(null, T)).toBe('');
    expect(formatRelativeEditedAt(undefined, T)).toBe('');
    expect(formatRelativeEditedAt(Number.NaN, T)).toBe('');
    expect(formatRelativeEditedAt(Number.POSITIVE_INFINITY, T)).toBe('');
  });

  it('says "just now" for very recent edits', () => {
    expect(formatRelativeEditedAt(T - 2_000, T)).toBe('Edited just now');
  });

  it('reports seconds for sub-minute edits', () => {
    expect(formatRelativeEditedAt(T - 17_000, T)).toBe('Edited 17 seconds ago');
  });

  it('reports minutes for sub-hour edits, singular vs plural', () => {
    expect(formatRelativeEditedAt(T - 60_000, T)).toBe('Edited 1 minute ago');
    expect(formatRelativeEditedAt(T - 5 * 60_000, T)).toBe('Edited 5 minutes ago');
  });

  it('reports hours, singular vs plural', () => {
    expect(formatRelativeEditedAt(T - 60 * 60_000, T)).toBe('Edited 1 hour ago');
    expect(formatRelativeEditedAt(T - 3 * 60 * 60_000, T)).toBe('Edited 3 hours ago');
  });

  it('reports days for sub-week edits', () => {
    const day = 24 * 60 * 60_000;
    expect(formatRelativeEditedAt(T - day, T)).toBe('Edited 1 day ago');
    expect(formatRelativeEditedAt(T - 3 * day, T)).toBe('Edited 3 days ago');
  });

  it('falls back to an absolute date for >= 1 week', () => {
    const week = 7 * 24 * 60 * 60_000;
    const out = formatRelativeEditedAt(T - week, T);
    expect(out.startsWith('Edited ')).toBe(true);
    expect(out).not.toContain('days ago');
  });

  it('returns "Edited just now" rather than negative time when clock skews', () => {
    // Future timestamp (clock skew) should not produce "Edited -3 seconds ago".
    expect(formatRelativeEditedAt(T + 5_000, T)).toBe('Edited just now');
  });
});
