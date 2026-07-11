import { describe, expect, it } from 'vitest';
import { RETENTION_POLICY, isExpired, retentionCutoffMs } from './retention.js';

const DAY = 86_400_000;

describe('retention policy (LUM-0041)', () => {
  it('computes the cutoff as now minus the window', () => {
    const now = 10_000 * DAY;
    expect(retentionCutoffMs(730, now)).toBe(now - 730 * DAY);
    expect(retentionCutoffMs(90, now)).toBe(now - 90 * DAY);
  });

  it('flags a row older than the window and spares a recent one', () => {
    const now = 10_000 * DAY;
    expect(isExpired(730, now - 800 * DAY, now)).toBe(true);
    expect(isExpired(730, now - 1 * DAY, now)).toBe(false);
    // Exactly at the cutoff is NOT expired (strictly-before boundary).
    expect(isExpired(730, now - 730 * DAY, now)).toBe(false);
  });

  it('every policy category has a positive window and a stable key', () => {
    for (const c of RETENTION_POLICY) {
      expect(c.retentionDays).toBeGreaterThan(0);
      expect(c.key).toMatch(/^[a-z_]+$/);
    }
    expect(RETENTION_POLICY.some((c) => c.key === 'usage_event')).toBe(true);
  });
});
