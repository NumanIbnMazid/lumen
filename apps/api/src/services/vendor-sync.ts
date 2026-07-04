import { liveSkuForAccuracy, sttCostUsd } from '@lumen/billing-core';
import type {
  ProviderRateCard,
  SpeechmaticsPortalBreakdownEntry,
  VendorBillingSnapshot,
  VendorReconciliationRow,
  VendorUsageBreakdownRow,
} from '@lumen/shared-contracts';
import type { ControlPlaneStore } from '../db/port.js';
import type { ApiEnv } from '../env.js';
import {
  FakeSpeechmaticsUsageClient,
  HttpSpeechmaticsUsageClient,
  type SpeechmaticsUsageClient,
  formatUsageDate,
  speechmaticsRegionFromEnv,
} from '../providers/speechmatics-usage.js';
import { portalBreakdownRowsFromEntries } from './vendor-usage-breakdown.js';

export function createSpeechmaticsUsageClient(env: ApiEnv): SpeechmaticsUsageClient {
  if (!env.speechmaticsApiKey) return new FakeSpeechmaticsUsageClient();
  return new HttpSpeechmaticsUsageClient(
    env.speechmaticsApiKey,
    speechmaticsRegionFromEnv(env.speechmaticsRegion)
  );
}

function usageUntilDate(periodEnd: number): string {
  return formatUsageDate(periodEnd);
}

export async function syncSpeechmaticsVendorSnapshot(
  store: ControlPlaneStore,
  client: SpeechmaticsUsageClient,
  rateCards: readonly ProviderRateCard[],
  periodStart: number,
  periodEnd: number,
  nowMs: number
): Promise<VendorBillingSnapshot> {
  const since = formatUsageDate(periodStart);
  const until = usageUntilDate(periodEnd);
  const report = await client.fetchUsage({ since, until });

  const blendedRate =
    rateCards.find((c) => c.provider === 'speechmatics' && c.sku === liveSkuForAccuracy('standard'))
      ?.unitCostUsd ?? 0.24;
  const reportedCostUsd = sttCostUsd(report.totalDurationSeconds, blendedRate);

  const snapshot: VendorBillingSnapshot = {
    id: `vbs_sm_${nowMs}`,
    provider: 'speechmatics',
    periodStart,
    periodEnd,
    billableSeconds: report.totalDurationSeconds,
    inTokens: null,
    outTokens: null,
    reportedCostUsd,
    source: 'speechmatics_api',
    fetchedAt: nowMs,
  };
  await store.upsertVendorBillingSnapshot(snapshot);
  return snapshot;
}

export async function recordManualSpeechmaticsPortalSnapshot(
  store: ControlPlaneStore,
  args: {
    periodStart: number;
    periodEnd: number;
    reportedCostUsd: number;
    billableSeconds: number;
    breakdown?: readonly SpeechmaticsPortalBreakdownEntry[];
    nowMs: number;
  }
): Promise<VendorBillingSnapshot> {
  let usageBreakdown: VendorUsageBreakdownRow[] | undefined;
  if (args.breakdown?.length) {
    usageBreakdown = portalBreakdownRowsFromEntries(args.breakdown, args.reportedCostUsd);
  }

  const snapshot: VendorBillingSnapshot = {
    id: `vbs_sm_portal_${args.nowMs}`,
    provider: 'speechmatics',
    periodStart: args.periodStart,
    periodEnd: args.periodEnd,
    billableSeconds: args.billableSeconds,
    inTokens: null,
    outTokens: null,
    reportedCostUsd: args.reportedCostUsd,
    source: 'speechmatics_portal',
    fetchedAt: args.nowMs,
    ...(usageBreakdown ? { usageBreakdown } : {}),
  };
  await store.upsertVendorBillingSnapshot(snapshot);
  return snapshot;
}

export async function recordManualAssemblyAiSnapshot(
  store: ControlPlaneStore,
  args: {
    periodStart: number;
    periodEnd: number;
    reportedCostUsd: number;
    billableSeconds?: number;
    inTokens?: number;
    outTokens?: number;
    nowMs: number;
  }
): Promise<VendorBillingSnapshot> {
  const snapshot: VendorBillingSnapshot = {
    id: `vbs_aai_${args.nowMs}`,
    provider: 'assemblyai',
    periodStart: args.periodStart,
    periodEnd: args.periodEnd,
    billableSeconds: args.billableSeconds ?? null,
    inTokens: args.inTokens ?? null,
    outTokens: args.outTokens ?? null,
    reportedCostUsd: args.reportedCostUsd,
    source: 'manual',
    fetchedAt: args.nowMs,
  };
  await store.upsertVendorBillingSnapshot(snapshot);
  return snapshot;
}

export function buildReconciliationRows(args: {
  byProvider: Array<{
    provider: 'speechmatics' | 'assemblyai';
    estCostUsd: number;
    billableHours: number;
    inTokens: number;
    outTokens: number;
  }>;
  snapshots: readonly VendorBillingSnapshot[];
}): VendorReconciliationRow[] {
  const latestApi = new Map<'speechmatics' | 'assemblyai', VendorBillingSnapshot>();
  const latestPortal = new Map<'speechmatics' | 'assemblyai', VendorBillingSnapshot>();
  const latestManual = new Map<'speechmatics' | 'assemblyai', VendorBillingSnapshot>();

  for (const s of [...args.snapshots].sort((a, b) => b.fetchedAt - a.fetchedAt)) {
    if (s.source === 'speechmatics_api' && !latestApi.has(s.provider)) {
      latestApi.set(s.provider, s);
    }
    if (s.source === 'speechmatics_portal' && !latestPortal.has(s.provider)) {
      latestPortal.set(s.provider, s);
    }
    if (s.source === 'manual' && !latestManual.has(s.provider)) {
      latestManual.set(s.provider, s);
    }
  }

  return args.byProvider.map((internal) => {
    const apiSnap = latestApi.get(internal.provider);
    const portalSnap = latestPortal.get(internal.provider);
    const manualSnap = latestManual.get(internal.provider);

    const vendorReportedCostUsd = apiSnap?.reportedCostUsd ?? null;
    const vendorReportedHours =
      apiSnap?.billableSeconds != null ? apiSnap.billableSeconds / 3600 : null;

    const portalReportedCostUsd =
      portalSnap?.reportedCostUsd ?? manualSnap?.reportedCostUsd ?? null;
    const portalReportedHours =
      portalSnap?.billableSeconds != null
        ? portalSnap.billableSeconds / 3600
        : manualSnap?.billableSeconds != null
          ? manualSnap.billableSeconds / 3600
          : null;

    const compareCost = portalReportedCostUsd ?? vendorReportedCostUsd;
    const deltaCostUsd = compareCost != null ? internal.estCostUsd - compareCost : 0;
    const deltaFraction =
      compareCost != null && compareCost > 0 ? deltaCostUsd / compareCost : null;

    let vendorSource: VendorReconciliationRow['vendorSource'] = 'not_synced';
    let note: string | undefined;
    if (internal.provider === 'assemblyai') {
      vendorSource = manualSnap ? 'manual' : 'unavailable';
      if (!manualSnap) {
        note = 'AssemblyAI has no public billing API — record spend from the dashboard manually.';
      }
    } else if (portalSnap) {
      vendorSource = 'speechmatics_portal';
      note = 'Portal invoice snapshot — authoritative for Speechmatics billing period.';
    } else if (apiSnap?.source === 'speechmatics_api') {
      vendorSource = 'speechmatics_api';
      note =
        'Batch usage API only (often excludes realtime). Enter portal snapshot to match invoice hours/cost.';
    }

    return {
      provider: internal.provider,
      internalEstCostUsd: internal.estCostUsd,
      internalBillableHours: internal.billableHours,
      internalInTokens: internal.inTokens,
      internalOutTokens: internal.outTokens,
      vendorReportedCostUsd,
      vendorReportedHours,
      portalReportedCostUsd,
      portalReportedHours,
      vendorSource,
      deltaCostUsd,
      deltaFraction,
      lastSyncedAt: portalSnap?.fetchedAt ?? apiSnap?.fetchedAt ?? manualSnap?.fetchedAt ?? null,
      ...(note ? { note } : {}),
    };
  });
}
