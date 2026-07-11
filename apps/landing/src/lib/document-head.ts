import type { LandingMeta } from './landing-content.js';

export interface HeadTag {
  /** Which attribute keys the tag: name="description" vs property="og:title". */
  key: 'name' | 'property';
  attr: string;
  content: string;
}

export interface HeadLink {
  rel: string;
  href: string;
}

export interface HeadTags {
  title: string;
  tags: HeadTag[];
  links: HeadLink[];
}

/**
 * Pure derivation of the document head from landing meta. Kept separate from the
 * DOM write so it is testable in a plain node env (no jsdom dependency).
 */
export function buildHeadTags(meta: LandingMeta): HeadTags {
  return {
    title: meta.title,
    tags: [
      { key: 'name', attr: 'description', content: meta.description },
      // Explicit crawl directive — per route: auth/checkout pages are noindex.
      { key: 'name', attr: 'robots', content: meta.robots ?? 'index, follow' },
      { key: 'property', attr: 'og:title', content: meta.ogTitle },
      { key: 'property', attr: 'og:description', content: meta.ogDescription },
      { key: 'property', attr: 'og:type', content: meta.ogType },
      { key: 'property', attr: 'og:url', content: meta.url },
      { key: 'property', attr: 'og:site_name', content: 'Lumen' },
      { key: 'property', attr: 'og:locale', content: meta.locale },
      // Share image — required for the large-image cards below to actually render.
      { key: 'property', attr: 'og:image', content: meta.ogImage },
      { key: 'property', attr: 'og:image:alt', content: meta.ogImageAlt },
      { key: 'property', attr: 'og:image:width', content: '1200' },
      { key: 'property', attr: 'og:image:height', content: '630' },
      { key: 'name', attr: 'twitter:card', content: 'summary_large_image' },
      { key: 'name', attr: 'twitter:title', content: meta.ogTitle },
      { key: 'name', attr: 'twitter:description', content: meta.ogDescription },
      { key: 'name', attr: 'twitter:image', content: meta.ogImage },
      { key: 'name', attr: 'twitter:image:alt', content: meta.ogImageAlt },
    ],
    // Canonical URL so crawlers dedupe query-string / referral variants of the page.
    links: [{ rel: 'canonical', href: meta.url }],
  };
}

/** Apply the derived head to the live document (upsert each tag/link by selector). */
export function applyDocumentHead(meta: LandingMeta): void {
  if (typeof document === 'undefined') return;
  const head = buildHeadTags(meta);
  document.title = head.title;
  for (const tag of head.tags) {
    const selector = `meta[${tag.key}="${tag.attr}"]`;
    let el = document.head.querySelector<HTMLMetaElement>(selector);
    if (!el) {
      el = document.createElement('meta');
      el.setAttribute(tag.key, tag.attr);
      document.head.appendChild(el);
    }
    el.setAttribute('content', tag.content);
  }
  for (const link of head.links) {
    const selector = `link[rel="${link.rel}"]`;
    let el = document.head.querySelector<HTMLLinkElement>(selector);
    if (!el) {
      el = document.createElement('link');
      el.setAttribute('rel', link.rel);
      document.head.appendChild(el);
    }
    el.setAttribute('href', link.href);
  }
}
