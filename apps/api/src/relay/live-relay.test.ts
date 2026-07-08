import { describe, expect, it } from 'vitest';
import { JtiGuard } from './live-relay.js';

describe('JtiGuard — relay ticket single-use / replay defense', () => {
  it('allows a jti once and refuses the replay', () => {
    const g = new JtiGuard();
    const exp = Date.now() + 30_000;
    expect(g.tryUse('jti-1', exp)).toBe(true);
    expect(g.tryUse('jti-1', exp)).toBe(false); // replay refused
    expect(g.tryUse('jti-2', exp)).toBe(true); // distinct ticket ok
  });

  it('sweeps expired jtis so the set stays bounded and old ids free up', () => {
    const g = new JtiGuard();
    // Already-expired entry: recorded, but a later sweep drops it. We assert the
    // replay guard still holds within the (short) validity window.
    const past = Date.now() - 1;
    expect(g.tryUse('old', past)).toBe(true);
    // A fresh call sweeps expired entries; 'old' is gone, so a reissued id with a
    // future exp is accepted (tickets are one-shot within their 30s window).
    expect(g.tryUse('old', Date.now() + 30_000)).toBe(true);
  });
});
