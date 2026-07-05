import { describe, expect, it } from 'vitest';
import { navIdFromPath } from './nav.js';

describe('navIdFromPath', () => {
  it('maps URL paths to nav ids', () => {
    expect(navIdFromPath('/')).toBe('overview');
    expect(navIdFromPath('/plans')).toBe('plans');
    expect(navIdFromPath('/plan-studio')).toBe('plan-studio');
    expect(navIdFromPath('/pricing')).toBe('pricing');
    expect(navIdFromPath('/vendor-ops')).toBe('vendor-ops');
    expect(navIdFromPath('/vendor-routing')).toBe('vendor-routing');
    expect(navIdFromPath('/config-rollouts')).toBe('config-rollouts');
  });

  it('falls back to overview for unknown paths', () => {
    expect(navIdFromPath('/unknown')).toBe('overview');
  });
});
