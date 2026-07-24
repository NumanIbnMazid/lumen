import { describe, expect, it } from 'vitest';
import {
  RECAP_LAYOUT_GROUPED_MARKER,
  buildDocumentMarkdown,
  isSpecialActionsHeadingText,
  parseSummaryMarkdown,
  recapSectionHeadingElements,
} from './summaryMarkdown.js';

describe('isSpecialActionsHeadingText', () => {
  it('recognizes actions synonyms', () => {
    expect(isSpecialActionsHeadingText('actions')).toBe(true);
    expect(isSpecialActionsHeadingText('action items')).toBe(true);
    expect(isSpecialActionsHeadingText('next steps')).toBe(true);
  });

  it('returns false for recap headings', () => {
    expect(isSpecialActionsHeadingText('decisions')).toBe(false);
    expect(isSpecialActionsHeadingText('')).toBe(false);
  });
});

describe('buildDocumentMarkdown', () => {
  it('builds flat sections without groups', () => {
    const md = buildDocumentMarkdown({
      title: 'Q4 Planning',
      sections: [
        { title: 'Goals', content: 'Grow revenue.' },
        { title: 'Risks', content: 'Staffing.' },
      ],
      actionItems: [],
    });
    expect(md).toContain('# Q4 Planning');
    expect(md).toContain('## Goals');
    expect(md).toContain('Grow revenue.');
    expect(md).not.toContain(RECAP_LAYOUT_GROUPED_MARKER);
  });

  it('inserts grouped marker and ## group + ### sections when group present', () => {
    const md = buildDocumentMarkdown({
      title: 'Sync',
      sections: [
        { title: 'Done', content: 'Shipped X.', group: 'Progress' },
        { title: 'Next', content: 'Ship Y.', group: 'Progress' },
      ],
      actionItems: [],
    });
    expect(md).toContain(RECAP_LAYOUT_GROUPED_MARKER);
    expect(md).toContain('## Progress');
    expect(md).toContain('### Done');
    expect(md).toContain('Shipped X.');
  });

  it('does not repeat provider or single-section group headings', () => {
    const md = buildDocumentMarkdown({
      title: 'Sync',
      sections: [
        {
          title: 'At a glance',
          content: '### Key outcomes\n\n- Shipped the redirect.',
          group: 'At a glance',
        },
      ],
      actionItems: [],
    });

    expect(md.match(/^## At a glance$/gm)).toHaveLength(1);
    expect(md).not.toContain('### At a glance');
    expect(md).not.toContain('### Key outcomes');
    expect(md).toContain('- Shipped the redirect.');
  });

  it('appends Actions list when action items exist', () => {
    const md = buildDocumentMarkdown({
      title: 'T',
      sections: [{ title: 'A', content: 'body' }],
      actionItems: ['One task', 'Two'],
    });
    expect(md).toContain('## Actions');
    expect(md).toContain('- One task');
    expect(md).toContain('- Two');
  });

  it('renders structured action items once when the template also returned an Actions section', () => {
    const md = buildDocumentMarkdown({
      title: 'T',
      sections: [
        { title: 'Decisions', content: '- Ship Tuesday.' },
        { title: 'Actions', content: '- Mina to run the check.' },
      ],
      actionItems: ['Mina to run the check.'],
    });

    expect(md.match(/Mina to run the check\./g)).toHaveLength(1);
    expect(md).toContain('## Actions');
  });

  it('preserves purpose-specific follow-through sections', () => {
    const md = buildDocumentMarkdown({
      title: 'Retrospective',
      sections: [
        { title: 'Commitments', content: 'Keep pairing.' },
        { title: 'Experiments & owners', content: 'Mina will trial smaller batches.' },
        { title: 'Mutual next steps', content: 'Review together next week.' },
      ],
      actionItems: [],
    });

    expect(md).toContain('## Commitments');
    expect(md).toContain('## Experiments & owners');
    expect(md).toContain('## Mutual next steps');
  });
});

describe('parseSummaryMarkdown', () => {
  it('parses title and flat ## sections', () => {
    const md = `# My recap

## Overview

Hello world.

## Actions

- [ ] Buy milk
`;
    const p = parseSummaryMarkdown(md);
    expect(p.title).toBe('My recap');
    expect(p.sections.map((s) => s.title)).toContain('Overview');
    expect(p.sections.find((s) => s.title === 'Overview')?.content).toContain('Hello world.');
    expect(p.actionItems).toContain('Buy milk');
  });

  it('parses grouped layout after marker', () => {
    const md = `# Grouped

${RECAP_LAYOUT_GROUPED_MARKER}

## Bucket A

### First

Content one.

### Second

Content two.

## Actions

- Done
`;
    const p = parseSummaryMarkdown(md);
    expect(p.title).toBe('Grouped');
    expect(p.sections.length).toBe(2);
    expect(p.sections[0]?.title).toBe('First');
    expect(p.sections[0]?.content.trim()).toBe('Content one.');
    expect(p.actionItems).toContain('Done');
  });

  it('normalizes CRLF', () => {
    const p = parseSummaryMarkdown('# T\r\n\r\n## Sec\r\n\r\nBody\r\n');
    expect(p.title).toBe('T');
    expect(p.sections[0]?.content).toContain('Body');
  });

  it('defaults title when missing', () => {
    const p = parseSummaryMarkdown('## Only section\n\ntext');
    expect(p.title).toBe('Meeting summary');
    expect(p.sections.some((s) => s.title === 'Only section')).toBe(true);
  });
});

describe('recapSectionHeadingElements', () => {
  it('prefers h3 elements when present', () => {
    const root = document.createElement('div');
    const h2 = document.createElement('h2');
    h2.textContent = 'Group';
    const h3 = document.createElement('h3');
    h3.textContent = 'Section';
    root.append(h2, h3);
    expect(recapSectionHeadingElements(root)).toEqual([h3]);
  });

  it('uses h2 except trailing Actions heading', () => {
    const root = document.createElement('div');
    const h1 = document.createElement('h2');
    h1.textContent = 'Recap';
    const h2 = document.createElement('h2');
    h2.textContent = 'Actions';
    root.append(h1, h2);
    const els = recapSectionHeadingElements(root);
    expect(els.length).toBe(1);
    expect(els[0]?.textContent).toBe('Recap');
  });

  it('returns empty for null root', () => {
    expect(recapSectionHeadingElements(null)).toEqual([]);
  });
});
