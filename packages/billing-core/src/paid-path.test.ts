import type { EntitlementSnapshot } from '@lumen/shared-contracts';
import { describe, expect, it } from 'vitest';
import { paidPathCapabilities } from './quota.js';

const NOW = 1_760_000_000_000;

function snapshot(overrides: Partial<EntitlementSnapshot> = {}): EntitlementSnapshot {
  return {
    userId: 'user_1',
    planSlug: 'pro',
    planRevisionId: 'rev_pro_1',
    status: 'active',
    includedMinutes: 1200,
    minutesUsed: 100,
    minutesRemaining: 1100,
    aiCredits: 6000,
    aiCreditsUsed: 10,
    aiCreditsRemaining: 5990,
    concurrencyLimit: 2,
    byokEnabled: false,
    features: {
      aiAssistant: true,
      batchReprocess: true,
      cloudSync: true,
      export: true,
      teamAdmin: false,
    },
    periodEnd: NOW + 30 * 86_400_000,
    issuedAt: NOW,
    expiresAt: NOW + 7 * 86_400_000,
    ...overrides,
  };
}

const byKey = (rows: ReturnType<typeof paidPathCapabilities>, key: string) =>
  rows.find((r) => r.key === key);

describe('paidPathCapabilities', () => {
  it('reports every paid-path capability enabled for a healthy Pro account', () => {
    const rows = paidPathCapabilities(snapshot(), { activeSessions: 0, nowMs: NOW });
    expect(rows.map((r) => r.key)).toEqual([
      'capture',
      'transcript.batch',
      'transcript.ai',
      'correction.sync',
    ]);
    expect(rows.every((r) => r.enabled)).toBe(true);
  });

  it('blocks capture at the concurrency limit but leaves sync enabled', () => {
    const rows = paidPathCapabilities(snapshot(), { activeSessions: 2, nowMs: NOW });
    expect(byKey(rows, 'capture')?.enabled).toBe(false);
    expect(byKey(rows, 'capture')?.reason).toBe('concurrency_limit');
    expect(byKey(rows, 'correction.sync')?.enabled).toBe(true);
  });

  it('blocks minute-metered capture but not credit-metered AI when minutes are out', () => {
    const rows = paidPathCapabilities(snapshot({ minutesRemaining: 0 }), {
      activeSessions: 0,
      nowMs: NOW,
    });
    expect(byKey(rows, 'capture')?.reason).toBe('minutes_exhausted');
    expect(byKey(rows, 'transcript.ai')?.enabled).toBe(true);
  });

  it('blocks AI on credits exhausted and on a missing feature flag', () => {
    const noCredits = paidPathCapabilities(snapshot({ aiCreditsRemaining: 0 }), {
      activeSessions: 0,
      nowMs: NOW,
    });
    expect(byKey(noCredits, 'transcript.ai')?.reason).toBe('credits_exhausted');

    const noFeature = paidPathCapabilities(
      snapshot({
        features: {
          aiAssistant: false,
          batchReprocess: true,
          cloudSync: true,
          export: true,
          teamAdmin: false,
        },
      }),
      { activeSessions: 0, nowMs: NOW }
    );
    expect(byKey(noFeature, 'transcript.ai')?.reason).toBe('feature_not_in_plan');
  });

  it('blocks everything once the offline snapshot has expired', () => {
    const rows = paidPathCapabilities(snapshot({ expiresAt: NOW - 1 }), {
      activeSessions: 0,
      nowMs: NOW,
    });
    expect(rows.every((r) => !r.enabled)).toBe(true);
    expect(rows.every((r) => r.reason === 'snapshot_expired')).toBe(true);
  });

  it('blocks the whole path for an inactive subscription', () => {
    const rows = paidPathCapabilities(snapshot({ status: 'canceled' }), {
      activeSessions: 0,
      nowMs: NOW,
    });
    expect(byKey(rows, 'capture')?.reason).toBe('subscription_inactive');
    expect(byKey(rows, 'correction.sync')?.reason).toBe('subscription_inactive');
  });
});
