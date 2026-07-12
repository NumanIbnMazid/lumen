import { describe, expect, it } from 'vitest';
import { checkoutPlanStatus } from './checkout-plan.js';

const config = {
  prices: [
    { planSlug: 'starter' },
    { planSlug: 'pro' },
    { planSlug: 'team' }, // present even if its paddlePriceId were null
  ],
};

describe('checkoutPlanStatus', () => {
  it('treats the free trial specially (no Paddle price needed)', () => {
    expect(checkoutPlanStatus('trial', null)).toBe('trial');
    expect(checkoutPlanStatus('trial', config)).toBe('trial');
  });

  it('is pending until config loads (never flags unknown prematurely)', () => {
    expect(checkoutPlanStatus('bogus', null)).toBe('pending');
    expect(checkoutPlanStatus('pro', null)).toBe('pending');
  });

  it('accepts a real public plan once config is loaded', () => {
    expect(checkoutPlanStatus('starter', config)).toBe('known');
    expect(checkoutPlanStatus('pro', config)).toBe('known');
    expect(checkoutPlanStatus('team', config)).toBe('known');
  });

  it('flags an unknown plan slug so we do not render a bogus checkout', () => {
    expect(checkoutPlanStatus('bogus', config)).toBe('unknown');
    expect(checkoutPlanStatus('', config)).toBe('unknown');
    expect(checkoutPlanStatus('Pro', config)).toBe('unknown'); // case-sensitive slug
  });
});
