import { describe, expect, it } from 'vitest';
import { SEED_RATE_CARDS, makeRateLookup } from './catalog.js';

describe('strict vendor rate lookup', () => {
  it('reports a structured missing card instead of inventing a zero price', () => {
    expect(() => makeRateLookup(SEED_RATE_CARDS)('meta', 'rt_standard')).toThrow(
      expect.objectContaining({
        name: 'MissingRateCardError',
        vendorId: 'meta',
        sku: 'rt_standard',
      })
    );
  });
  it('retains configured free rates and first-match behavior', () => {
    const card = SEED_RATE_CARDS[0];
    if (!card) throw new Error('seed fixture missing');
    const rates = makeRateLookup([{ ...card, unitCostUsd: 0 }, card]);
    expect(rates(card.provider, card.sku)).toBe(0);
  });
});
