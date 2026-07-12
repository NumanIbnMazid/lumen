import { describe, expect, it } from 'vitest';
import { buildHeadTags } from './document-head.js';
import {
  ACCOUNT_META,
  CHECKOUT_META,
  LANDING_META,
  LOGIN_META,
  legalMeta,
} from './landing-content.js';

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

  it('provides a share image so the large-image cards actually render (LUM-0038)', () => {
    const head = buildHeadTags(LANDING_META);
    const find = (attr: string) => head.tags.find((t) => t.attr === attr);
    // A summary_large_image card without an image renders blank — both must be set.
    expect(find('og:image')?.content).toBe(LANDING_META.ogImage);
    expect(find('twitter:image')?.content).toBe(LANDING_META.ogImage);
    expect(find('og:image:alt')?.content).toBe(LANDING_META.ogImageAlt);
    expect(find('og:image:width')?.content).toBe('1200');
    expect(find('og:image:height')?.content).toBe('630');
    // Must be a RASTER format — Facebook / X / LinkedIn / Slack ignore SVG og:images,
    // which would render every share as a blank card (regression guard for that bug).
    expect(LANDING_META.ogImage).toMatch(/\.(png|jpe?g|webp)$/i);
  });

  it('emits site_name, locale, robots, and a canonical link (LUM-0038)', () => {
    const head = buildHeadTags(LANDING_META);
    const find = (attr: string) => head.tags.find((t) => t.attr === attr);
    expect(find('og:site_name')?.content).toBe('Lumen');
    expect(find('og:locale')?.content).toBe(LANDING_META.locale);
    expect(find('robots')?.content).toBe('index, follow');
    expect(head.links).toContainEqual({ rel: 'canonical', href: LANDING_META.url });
  });

  it('noindexes auth/checkout routes and gives each its own canonical + title (LUM-0038)', () => {
    for (const meta of [LOGIN_META, ACCOUNT_META, CHECKOUT_META]) {
      const head = buildHeadTags(meta);
      const find = (attr: string) => head.tags.find((t) => t.attr === attr);
      // Private/thin pages must never rank.
      expect(find('robots')?.content).toBe('noindex, nofollow');
      // Distinct title + a self canonical so they aren't seen as duplicates of home.
      expect(head.title).not.toBe(LANDING_META.title);
      expect(head.links).toContainEqual({ rel: 'canonical', href: meta.url });
      expect(meta.url).not.toBe(LANDING_META.url);
    }
  });

  it('legal pages are indexable with a per-slug canonical + title (LUM-0038)', () => {
    const meta = legalMeta('privacy', 'Privacy Policy');
    const head = buildHeadTags(meta);
    const find = (attr: string) => head.tags.find((t) => t.attr === attr);
    expect(head.title).toBe('Privacy Policy · Lumen');
    expect(find('robots')?.content).toBe('index, follow');
    expect(head.links).toContainEqual({
      rel: 'canonical',
      href: 'https://lumen.app/legal/privacy',
    });
    // The share image is inherited from the base meta (no per-page art needed).
    expect(find('og:image')?.content).toBe(LANDING_META.ogImage);
  });
});
