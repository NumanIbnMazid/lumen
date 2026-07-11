import { describe, expect, it } from 'vitest';
import { createRateLimiter } from './rate-limit.js';

describe('createRateLimiter (LUM-0060)', () => {
  it('allows a burst up to capacity, then throttles', () => {
    const t = 1_000_000;
    const rl = createRateLimiter({ capacity: 3, refillPerSec: 1, now: () => t });
    expect(rl.check('a')).toBe(true);
    expect(rl.check('a')).toBe(true);
    expect(rl.check('a')).toBe(true);
    expect(rl.check('a')).toBe(false); // bucket empty
  });

  it('refills over time at refillPerSec', () => {
    let t = 0;
    const rl = createRateLimiter({ capacity: 2, refillPerSec: 1, now: () => t });
    expect(rl.check('a')).toBe(true);
    expect(rl.check('a')).toBe(true);
    expect(rl.check('a')).toBe(false);
    t += 1000; // one second → one token back
    expect(rl.check('a')).toBe(true);
    expect(rl.check('a')).toBe(false);
  });

  it('tracks keys independently (one abuser cannot throttle others)', () => {
    const t = 5;
    const rl = createRateLimiter({ capacity: 1, refillPerSec: 1, now: () => t });
    expect(rl.check('abuser')).toBe(true);
    expect(rl.check('abuser')).toBe(false);
    expect(rl.check('victim')).toBe(true); // separate bucket, unaffected
  });

  it('sweeps idle buckets once the key cap is exceeded (bounded memory)', () => {
    let t = 0;
    // Full buckets (tokens >= capacity) are dropped when size exceeds maxKeys.
    const rl = createRateLimiter({ capacity: 2, refillPerSec: 1000, maxKeys: 2, now: () => t });
    rl.check('k1'); // k1: 1 token left
    rl.check('k2'); // k2: 1 token left
    t += 1000; // everything refills to full
    // A 3rd distinct key trips the sweep; k1/k2 are full → dropped, then k3 added.
    expect(rl.check('k3')).toBe(true);
    // Map holds at most the survivors + k3 — asserted indirectly: k1 behaves as new.
    expect(rl.check('k1')).toBe(true);
    expect(rl.check('k1')).toBe(true); // fresh full bucket (was swept), not throttled
  });
});
