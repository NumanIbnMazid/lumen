import { effectiveIncludedCredits, effectiveIncludedMinutes } from '@lumen/billing-core';
import type { UsageAdjustmentTotals } from '@lumen/shared-contracts';
import { describe, expect, it } from 'vitest';
import { InMemoryStore } from '../db/memory.js';
import { applyAdminUsageAdjustment, withEffectiveUsage } from './usage-adjustments.js';

const NOW = 1_700_000_000_000;

describe('applyAdminUsageAdjustment', () => {
  it('records a bonus grant and returns effective usage', async () => {
    const store = new InMemoryStore();
    const result = await applyAdminUsageAdjustment(
      store,
      'user_1',
      { direction: 'bonus', minutes: 100, aiCredits: 50 },
      'admin_1',
      NOW
    );
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    expect(result.response.usageAdjustments.bonusMinutes).toBe(100);
    expect(result.response.usageAdjustments.bonusAiCredits).toBe(50);
  });

  it('finds a bonus stamped under a lagged period end (LUM-0238)', async () => {
    const store = new InMemoryStore();
    // A lagged subscription period has its end extended to "now" on every
    // read, so the grant-time stamp and any later read disagree on the end.
    // Only period_start is stable, and it alone must identify the window.
    await store.recordUsageAdjustment({
      userId: 'user_1',
      periodStart: NOW - 1_000_000,
      periodEnd: NOW + 60_000,
      direction: 'bonus',
      minutes: 500,
      aiCredits: 100,
      actorUserId: null,
    });
    const totals = await store.getUsageAdjustmentTotals(
      'user_1',
      NOW - 1_000_000,
      NOW + 3_600_000
    );
    expect(totals.bonusMinutes).toBe(500);
    expect(totals.bonusAiCredits).toBe(100);
  });

  it('does not leak a rolled-over period bonus into the new window', async () => {
    const store = new InMemoryStore();
    await store.recordUsageAdjustment({
      userId: 'user_1',
      periodStart: NOW - 5_000_000,
      periodEnd: NOW - 2_000_000,
      direction: 'bonus',
      minutes: 500,
      aiCredits: 0,
      actorUserId: null,
    });
    const totals = await store.getUsageAdjustmentTotals(
      'user_1',
      NOW - 1_000_000,
      NOW + 3_600_000
    );
    expect(totals.bonusMinutes).toBe(0);
  });

  it('does not persist a development admin token identity into UUID actor storage', async () => {
    const store = new InMemoryStore();
    const result = await applyAdminUsageAdjustment(
      store,
      'user_1',
      { direction: 'bonus', minutes: 100 },
      'dev-admin',
      NOW
    );

    expect(result.ok).toBe(true);
    if (!result.ok) return;
    expect(result.response.adjustment.actorUserId).toBeNull();
  });

  it('records a usage reduction against recorded usage', async () => {
    const store = new InMemoryStore();
    await store.recordUsageEvents('user_1', [
      {
        clientEventId: '00000000-0000-4000-8000-000000000001',
        userId: 'user_1',
        kind: 'stt.stream.tick',
        meetingId: 'm1',
        billableSeconds: 3600,
        estCostUsd: 0,
        createdAt: NOW,
      },
    ]);

    const result = await applyAdminUsageAdjustment(
      store,
      'user_1',
      { direction: 'usage_reduction', minutes: 30 },
      'admin_1',
      NOW
    );
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    expect(result.response.usage.minutesUsed).toBe(30);
  });

  it('rejects reductions that would drive usage below zero', async () => {
    const store = new InMemoryStore();
    await store.recordUsageEvents('user_1', [
      {
        clientEventId: '00000000-0000-4000-8000-000000000002',
        userId: 'user_1',
        kind: 'stt.stream.tick',
        meetingId: 'm1',
        billableSeconds: 600,
        estCostUsd: 0,
        createdAt: NOW,
      },
    ]);

    const result = await applyAdminUsageAdjustment(
      store,
      'user_1',
      { direction: 'usage_reduction', minutes: 20 },
      'admin_1',
      NOW
    );
    expect(result.ok).toBe(false);
    if (result.ok) return;
    expect(result.error).toBe('reduction_exceeds_minutes_used');
    expect(result.status).toBe(409);
  });
});

describe('withEffectiveUsage', () => {
  it('combines bonus allowance math with reduced usage', () => {
    const totals: UsageAdjustmentTotals = {
      bonusMinutes: 25,
      bonusAiCredits: 10,
      reducedMinutes: 15,
      reducedAiCredits: 3,
    };
    const effective = withEffectiveUsage(
      {
        userId: 'u1',
        periodStart: 0,
        periodEnd: 1,
        minutesUsed: 100,
        aiCreditsUsed: 20,
      },
      totals
    );
    expect(effective.minutesUsed).toBe(85);
    expect(effective.aiCreditsUsed).toBe(17);
    expect(effectiveIncludedMinutes(1200, totals)).toBe(1225);
    expect(effectiveIncludedCredits(500, totals)).toBe(510);
  });
});
