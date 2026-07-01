import { SEED_RATE_CARDS } from '@lumen/billing-core';
import type { VendorBillingSnapshot } from '@lumen/shared-contracts';
import { describe, expect, it } from 'vitest';
import { InMemoryStore } from '../db/memory.js';
import { FakeSpeechmaticsUsageClient } from '../providers/speechmatics-usage.js';
import {
  buildReconciliationRows,
  recordManualAssemblyAiSnapshot,
  recordManualSpeechmaticsPortalSnapshot,
  syncSpeechmaticsVendorSnapshot,
} from './vendor-sync.js';

describe('buildReconciliationRows', () => {
  it('marks AssemblyAI as unavailable without manual snapshot', () => {
    const rows = buildReconciliationRows({
      byProvider: [
        {
          provider: 'assemblyai',
          estCostUsd: 12.5,
          billableHours: 0,
          inTokens: 1000,
          outTokens: 500,
        },
      ],
      snapshots: [],
    });
    expect(rows[0]?.vendorSource).toBe('unavailable');
    expect(rows[0]?.vendorReportedCostUsd).toBeNull();
  });

  it('computes delta when vendor API snapshot exists', () => {
    const snapshots: VendorBillingSnapshot[] = [
      {
        id: 'vbs_1',
        provider: 'speechmatics',
        periodStart: 0,
        periodEnd: 1,
        billableSeconds: 3600,
        inTokens: null,
        outTokens: null,
        reportedCostUsd: 10,
        source: 'speechmatics_api',
        fetchedAt: 100,
      },
    ];
    const rows = buildReconciliationRows({
      byProvider: [
        {
          provider: 'speechmatics',
          estCostUsd: 8,
          billableHours: 1,
          inTokens: 0,
          outTokens: 0,
        },
      ],
      snapshots,
    });
    expect(rows[0]?.vendorSource).toBe('speechmatics_api');
    expect(rows[0]?.deltaCostUsd).toBe(-2);
    expect(rows[0]?.deltaFraction).toBeCloseTo(-0.2);
  });

  it('prefers portal snapshot for reconciliation delta', () => {
    const snapshots: VendorBillingSnapshot[] = [
      {
        id: 'vbs_api',
        provider: 'speechmatics',
        periodStart: 0,
        periodEnd: 1,
        billableSeconds: 3600,
        inTokens: null,
        outTokens: null,
        reportedCostUsd: 0.24,
        source: 'speechmatics_api',
        fetchedAt: 100,
      },
      {
        id: 'vbs_portal',
        provider: 'speechmatics',
        periodStart: 0,
        periodEnd: 1,
        billableSeconds: 32 * 3600,
        inTokens: null,
        outTokens: null,
        reportedCostUsd: 6.51,
        source: 'speechmatics_portal',
        fetchedAt: 200,
      },
    ];
    const rows = buildReconciliationRows({
      byProvider: [
        {
          provider: 'speechmatics',
          estCostUsd: 3.6,
          billableHours: 6.46,
          inTokens: 0,
          outTokens: 0,
        },
      ],
      snapshots,
    });
    expect(rows[0]?.vendorSource).toBe('speechmatics_portal');
    expect(rows[0]?.portalReportedCostUsd).toBe(6.51);
    expect(rows[0]?.deltaCostUsd).toBeCloseTo(3.6 - 6.51);
  });
});

describe('vendor snapshot persistence', () => {
  it('stores Speechmatics sync result', async () => {
    const store = new InMemoryStore();
    const client = new FakeSpeechmaticsUsageClient();
    const now = Date.UTC(2026, 6, 2);
    const periodStart = Date.UTC(2026, 6, 1);
    const periodEnd = Date.UTC(2026, 7, 1);
    const snapshot = await syncSpeechmaticsVendorSnapshot(
      store,
      client,
      SEED_RATE_CARDS,
      periodStart,
      periodEnd,
      now
    );
    expect(snapshot.provider).toBe('speechmatics');
    const listed = await store.listVendorBillingSnapshots({ periodStart, periodEnd });
    expect(listed.some((s) => s.id === snapshot.id)).toBe(true);
  });

  it('stores manual AssemblyAI snapshot', async () => {
    const store = new InMemoryStore();
    const now = Date.UTC(2026, 6, 2);
    const periodStart = Date.UTC(2026, 6, 1);
    const periodEnd = Date.UTC(2026, 7, 1);
    const snapshot = await recordManualAssemblyAiSnapshot(store, {
      periodStart,
      periodEnd,
      reportedCostUsd: 42.5,
      nowMs: now,
    });
    expect(snapshot.source).toBe('manual');
    expect(snapshot.reportedCostUsd).toBe(42.5);
  });

  it('stores Speechmatics portal snapshot with breakdown', async () => {
    const store = new InMemoryStore();
    const now = Date.UTC(2026, 6, 2);
    const periodStart = Date.UTC(2026, 6, 1);
    const periodEnd = Date.UTC(2026, 7, 1);
    const snapshot = await recordManualSpeechmaticsPortalSnapshot(store, {
      periodStart,
      periodEnd,
      reportedCostUsd: 6.51,
      billableSeconds: 32 * 3600,
      breakdown: [{ channel: 'rt_enhanced', billableSeconds: 18 * 3600 }],
      nowMs: now,
    });
    expect(snapshot.source).toBe('speechmatics_portal');
    expect(snapshot.usageBreakdown?.length).toBe(1);
  });
});
