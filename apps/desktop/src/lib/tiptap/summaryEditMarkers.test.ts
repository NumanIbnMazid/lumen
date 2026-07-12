import { describe, expect, it } from 'vitest';
import { normaliseBlockText, originalLineSet } from './summaryEditMarkers.js';

// These two pure functions are the only bridge between a rendered recap block's
// text (a <li>/<p> with no Markdown marker) and the LLM-original Markdown lines.
// If the canonicalisation drifts, EVERY bulleted/numbered recap line silently
// flips to "edited" (or stops being detectable). Lock the contract.

describe('normaliseBlockText', () => {
  it('strips a leading dash/star list marker but keeps inner text', () => {
    expect(normaliseBlockText('- Item one')).toBe('Item one');
    expect(normaliseBlockText('* Item one')).toBe('Item one');
  });

  it('strips a leading ordered-list marker', () => {
    expect(normaliseBlockText('1. First point')).toBe('First point');
    expect(normaliseBlockText('12. Twelfth point')).toBe('Twelfth point');
  });

  it('strips a leading task-list checkbox (checked or not)', () => {
    expect(normaliseBlockText('[ ] Todo')).toBe('Todo');
    expect(normaliseBlockText('[x] Done')).toBe('Done');
    expect(normaliseBlockText('[X] Done')).toBe('Done');
  });

  it('trims leading and trailing whitespace', () => {
    expect(normaliseBlockText('   padded   ')).toBe('padded');
    expect(normaliseBlockText('  - bullet  ')).toBe('bullet');
  });

  it('only strips the FIRST marker — inner markers/brackets survive', () => {
    // A citation bracket or a mid-line dash is content, not a list marker.
    expect(normaliseBlockText('Revenue - up 10% [1]')).toBe('Revenue - up 10% [1]');
    expect(normaliseBlockText('- Ship v2 [see PRD]')).toBe('Ship v2 [see PRD]');
  });

  it('leaves already-clean text unchanged', () => {
    expect(normaliseBlockText('Plain line')).toBe('Plain line');
  });
});

describe('originalLineSet', () => {
  it('is empty for null/empty content', () => {
    expect(originalLineSet(null).size).toBe(0);
    expect(originalLineSet('').size).toBe(0);
  });

  it('marker-strips each line so a "- Item" original matches a plain block', () => {
    const set = originalLineSet('- Alpha\n- Beta');
    expect(set.has('Alpha')).toBe(true);
    expect(set.has('Beta')).toBe(true);
    // the raw markered form is NOT what a rendered <li> block would present
    expect(set.has('- Alpha')).toBe(false);
  });

  it('normalises CRLF and drops blank lines', () => {
    const set = originalLineSet('First\r\n\r\n  \nSecond\n');
    expect([...set].sort()).toEqual(['First', 'Second']);
  });

  it('collapses duplicate lines into one set entry', () => {
    const set = originalLineSet('- Same\n- Same\nSame');
    expect(set.size).toBe(1);
    expect(set.has('Same')).toBe(true);
  });
});
