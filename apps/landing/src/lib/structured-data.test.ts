import { describe, expect, it } from 'vitest';
import { LANDING_META } from './landing-content.js';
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
    // The multilingual wedge is declared to crawlers.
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
