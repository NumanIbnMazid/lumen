import { describe, expect, it } from 'vitest';
import { LANDING_META, SUPPORTED_LANGUAGE_TAGS } from './landing-content.js';
import { softwareApplicationJsonLd } from './structured-data.js';

describe('softwareApplicationJsonLd', () => {
  it('builds a valid schema.org SoftwareApplication object', () => {
    const ld = softwareApplicationJsonLd(LANDING_META);
    expect(ld['@context']).toBe('https://schema.org');
    expect(ld['@type']).toBe('SoftwareApplication');
    expect(ld.name).toBe('Lumen');
    expect(ld.description).toBe(LANDING_META.description);
    expect(ld.applicationCategory).toBe('BusinessApplication');
    expect(ld.url).toBe(LANDING_META.url);
    // Multilingual support declared to crawlers: the popular-language sample,
    // with Bengali first-class among them (not a single-language product).
    expect(ld.inLanguage).toEqual([...SUPPORTED_LANGUAGE_TAGS]);
    expect(ld.inLanguage.length).toBeGreaterThanOrEqual(8);
    expect(ld.inLanguage).toContain('en');
    expect(ld.inLanguage).toContain('bn');
    // Serialises to valid JSON (what the injected <script> emits).
    expect(() => JSON.parse(JSON.stringify(ld))).not.toThrow();
  });

  it('omits offers when none are given and includes them when provided', () => {
    expect(softwareApplicationJsonLd(LANDING_META).offers).toBeUndefined();
    const withOffers = softwareApplicationJsonLd(LANDING_META, [
      { price: '12', priceCurrency: 'USD', name: 'Pro' },
    ]);
    expect(withOffers.offers).toHaveLength(1);
    expect(withOffers.offers?.[0]).toEqual({
      '@type': 'Offer',
      price: '12',
      priceCurrency: 'USD',
      name: 'Pro',
    });
  });
});
