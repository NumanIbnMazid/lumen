import { type LandingMeta, SUPPORTED_LANGUAGE_TAGS } from './landing-content.js';

/** A schema.org offer, used when public plan prices are known. */
export interface JsonLdOffer {
  price: string;
  priceCurrency: string;
  name: string;
}

export interface SoftwareApplicationJsonLd {
  '@context': 'https://schema.org';
  '@type': 'SoftwareApplication';
  name: string;
  description: string;
  applicationCategory: 'BusinessApplication';
  operatingSystem: string;
  url: string;
  inLanguage: string[];
  offers?: Array<{
    '@type': 'Offer';
    price: string;
    priceCurrency: string;
    name: string;
  }>;
}

/**
 * Build the schema.org SoftwareApplication JSON-LD for the landing page. Pure so
 * it is testable without a DOM (mirrors document-head.ts). `offers` are optional
 * — passed only when public plan pricing is resolved.
 */
export function softwareApplicationJsonLd(
  meta: LandingMeta,
  offers?: readonly JsonLdOffer[]
): SoftwareApplicationJsonLd {
  const base: SoftwareApplicationJsonLd = {
    '@context': 'https://schema.org',
    '@type': 'SoftwareApplication',
    name: 'Lumen',
    description: meta.description,
    applicationCategory: 'BusinessApplication',
    operatingSystem: 'macOS, Windows',
    url: meta.url,
    // Multilingual support declared to crawlers: the most popular supported
    // languages (Bengali first-class among them), not a single-language product.
    inLanguage: [...SUPPORTED_LANGUAGE_TAGS],
  };
  if (offers && offers.length > 0) {
    base.offers = offers.map((o) => ({
      '@type': 'Offer',
      price: o.price,
      priceCurrency: o.priceCurrency,
      name: o.name,
    }));
  }
  return base;
}

/** Inject (or replace) the JSON-LD script tag in the document head. */
export function injectJsonLd(
  data: SoftwareApplicationJsonLd,
  id = 'ld-software-application'
): void {
  if (typeof document === 'undefined') return;
  let script = document.getElementById(id) as HTMLScriptElement | null;
  if (!script) {
    script = document.createElement('script');
    script.type = 'application/ld+json';
    script.id = id;
    document.head.appendChild(script);
  }
  script.textContent = JSON.stringify(data);
}
