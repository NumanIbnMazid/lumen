import { describe, expect, it } from 'vitest';
import { buildHeadTags } from './document-head.js';
import { LANDING_META } from './landing-content.js';

describe('buildHeadTags', () => {
  it('derives the title and the SEO/OG/twitter meta tags from landing meta', () => {
    const head = buildHeadTags(LANDING_META);
    expect(head.title).toBe(LANDING_META.title);

    const find = (attr: string) => head.tags.find((t) => t.attr === attr);
    expect(find('description')?.content).toBe(LANDING_META.description);
    expect(find('og:title')?.key).toBe('property');
    expect(find('og:title')?.content).toBe(LANDING_META.ogTitle);
    expect(find('twitter:card')?.content).toBe('summary_large_image');
    // og:* are property-keyed, twitter:* are name-keyed (crawler correctness).
    expect(
      head.tags.filter((t) => t.attr.startsWith('og:')).every((t) => t.key === 'property')
    ).toBe(true);
    expect(
      head.tags.filter((t) => t.attr.startsWith('twitter:')).every((t) => t.key === 'name')
    ).toBe(true);
  });
});
