import { makeRateLookup } from '@lumen/billing-core';
import type { VendorUsageSummaryExtended } from '@lumen/shared-contracts';
import type { VendorUsagePeriodQuery } from '@lumen/shared-contracts';
import type { ControlPlaneStore } from '../db/port.js';
import { recomputeUsageRowCostUsd } from './usage-enrich.js';
import { resolveVendorUsagePeriod } from './vendor-period.js';
import { buildReconciliationRows } from './vendor-sync.js';
import {
  buildInternalUsageBreakdown,
  buildVendorCostSummary,
  mergeSpeechmaticsBreakdownWithSnapshots,
} from './vendor-usage-breakdown.js';

const STT_KINDS = new Set<string>(['stt.stream.tick', 'stt.batch.complete']);

function providerForKind(kind: string): 'speechmatics' | 'assemblyai' {
  if (STT_KINDS.has(kind)) return 'speechmatics';
  return 'assemblyai';
}

export async function buildVendorUsageSummary(
  store: ControlPlaneStore,
  nowMs: number,
  periodQuery: VendorUsagePeriodQuery = {}
): Promise<VendorUsageSummaryExtended> {
  const resolved = resolveVendorUsagePeriod(periodQuery, nowMs);
  const { periodStart, periodEnd } = resolved;

  const [rows, subs, plans, appUsers, snapshots, rateCards] = await Promise.all([
    store.aggregateUsageInRange(periodStart, periodEnd),
    store.listSubscriptions(),
    store.listPlanRevisions(),
    store.listAppUsers(),
    store.listVendorBillingSnapshots({ periodStart, periodEnd }),
    store.listRateCards(),
  ]);

  const rates = makeRateLookup(rateCards);
  const planById = new Map(plans.map((p) => [p.id, p]));
  const emailById = new Map(appUsers.map((u) => [u.id, u.email]));

  const byKindMap = new Map<
    string,
    {
      kind: string;
      channel: string | null;
      provider: ReturnType<typeof providerForKind>;
      eventCount: number;
      billableSeconds: number;
      inTokens: number;
      outTokens: number;
      estCostUsd: number;
    }
  >();

  for (const row of rows) {
    const provider = providerForKind(row.kind);
    const estCostUsd = recomputeUsageRowCostUsd(row, rates, 'enhanced');
    const groupKey = `${row.kind}|${row.channel ?? ''}`;
    const existing = byKindMap.get(groupKey) ?? {
      kind: row.kind,
      channel: row.channel ?? null,
      provider,
      eventCount: 0,
      billableSeconds: 0,
      inTokens: 0,
      outTokens: 0,
      estCostUsd: 0,
    };
    existing.eventCount += row.eventCount;
    existing.billableSeconds += row.billableSeconds;
    existing.inTokens += row.inTokens;
    existing.outTokens += row.outTokens;
    existing.estCostUsd += estCostUsd;
    byKindMap.set(groupKey, existing);
  }

  const byKind = [...byKindMap.values()].sort((a, b) => b.estCostUsd - a.estCostUsd);

  const byProviderMap = new Map<
    ReturnType<typeof providerForKind>,
    {
      provider: ReturnType<typeof providerForKind>;
      estCostUsd: number;
      billableHours: number;
      inTokens: number;
      outTokens: number;
      eventCount: number;
    }
  >();

  for (const row of byKind) {
    const existing = byProviderMap.get(row.provider) ?? {
      provider: row.provider,
      estCostUsd: 0,
      billableHours: 0,
      inTokens: 0,
      outTokens: 0,
      eventCount: 0,
    };
    existing.estCostUsd += row.estCostUsd;
    existing.billableHours += row.billableSeconds / 3600;
    existing.inTokens += row.inTokens;
    existing.outTokens += row.outTokens;
    existing.eventCount += row.eventCount;
    byProviderMap.set(row.provider, existing);
  }

  const byProvider = [...byProviderMap.values()].sort((a, b) => b.estCostUsd - a.estCostUsd);
  const internalRows = buildInternalUsageBreakdown(byKind, rateCards, 'enhanced');
  const usageBreakdown = mergeSpeechmaticsBreakdownWithSnapshots({
    internalRows,
    snapshots,
    rateCards,
  });
  const { costSummary } = buildVendorCostSummary({ usageBreakdown, snapshots });
  const totalEstCostUsd = costSummary.internalEstCostUsd;

  const reconciliation = buildReconciliationRows({
    byProvider: byProvider.map((p) => ({
      provider: p.provider,
      estCostUsd: p.estCostUsd,
      billableHours: p.billableHours,
      inTokens: p.inTokens,
      outTokens: p.outTokens,
    })),
    snapshots,
  });

  const lastVendorSyncAt =
    snapshots.length > 0 ? Math.max(...snapshots.map((s) => s.fetchedAt)) : null;

  const activeSubscriptions = subs
    .filter((s) => s.status === 'active' || s.status === 'trialing')
    .map((s) => {
      const plan = planById.get(s.planRevisionId);
      return {
        userId: s.userId,
        email: emailById.get(s.userId) ?? null,
        planRevisionId: s.planRevisionId,
        planDisplayName: plan?.displayName ?? s.planRevisionId,
        status: s.status,
        currentPeriodEnd: s.currentPeriodEnd,
        priceUsd: plan?.priceUsd ?? 0,
      };
    })
    .sort((a, b) => a.currentPeriodEnd - b.currentPeriodEnd);

  return {
    periodStart,
    periodEnd,
    generatedAt: nowMs,
    byKind: byKind.map((row, index) => ({
      kind: row.kind,
      provider: row.provider,
      ...(row.channel ? { channel: row.channel } : {}),
      ...(internalRows[index]?.label ? { label: internalRows[index]?.label } : {}),
      eventCount: row.eventCount,
      billableSeconds: row.billableSeconds,
      inTokens: row.inTokens,
      outTokens: row.outTokens,
      estCostUsd: row.estCostUsd,
    })),
    byProvider,
    activeSubscriptions,
    totalEstCostUsd,
    reconciliation,
    lastVendorSyncAt,
    periodMode: resolved.mode,
    periodLabel: resolved.label,
    periodDescription: resolved.description,
    speechmaticsPortalHint: resolved.speechmaticsPortalHint,
    costSummary,
    usageBreakdown,
    speechmaticsBillingNote:
      'Speechmatics Pro tier bills on the 1st for prior-month usage. The batch usage API excludes realtime and the current UTC day — use portal snapshot for invoice reconciliation.',
    note: 'Internal ledger counts managed Lumen ingest only. Portal invoice row reflects your Speechmatics dashboard.',
  };
}

export { resolveVendorUsagePeriod, parseVendorUsagePeriodQuery } from './vendor-period.js';
