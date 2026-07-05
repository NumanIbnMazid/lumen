import type { LandingMeta } from './landing-content.js';

export interface HeadTag {
  /** Which attribute keys the tag: name="description" vs property="og:title". */
  key: 'name' | 'property';
  attr: string;
  content: string;
}

export interface HeadTags {
  title: string;
  tags: HeadTag[];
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
      { key: 'property', attr: 'og:title', content: meta.ogTitle },
      { key: 'property', attr: 'og:description', content: meta.ogDescription },
      { key: 'property', attr: 'og:type', content: meta.ogType },
      { key: 'property', attr: 'og:url', content: meta.url },
      { key: 'name', attr: 'twitter:card', content: 'summary_large_image' },
      { key: 'name', attr: 'twitter:title', content: meta.ogTitle },
      { key: 'name', attr: 'twitter:description', content: meta.ogDescription },
    ],
  };
}

/** Apply the derived head to the live document (upsert each meta tag by selector). */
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
}
