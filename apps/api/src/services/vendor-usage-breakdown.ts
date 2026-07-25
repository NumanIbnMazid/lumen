import { type RateLookup, makeRateLookup, sttCostUsd } from '@lumen/billing-core';
import type {
  AccuracyMode,
  ProviderRateCard,
  SpeechmaticsPortalBreakdownEntry,
  SpeechmaticsUsageChannel,
  VendorBillingSnapshot,
  VendorUsageBreakdownRow,
} from '@lumen/shared-contracts';
import { recomputeUsageRowCostUsd, resolveUsageRowChannel } from './usage-enrich.js';

const CHANNEL_LABEL: Record<string, string> = {
  rt_standard: 'Realtime · Standard',
  rt_enhanced: 'Realtime · Enhanced',
  batch_standard: 'Batch · Standard',
  batch_enhanced: 'Batch · Enhanced',
};

const KIND_LABEL: Record<string, string> = {
  'stt.stream.tick': 'Live STT (managed ingest)',
  'stt.batch.complete': 'Batch STT (managed ingest)',
  'recap.complete': 'Recap LLM',
  'chat.complete': 'Chat LLM',
  'chat.cross_meeting.complete': 'Cross-meeting chat LLM',
};

function skuForChannel(channel: SpeechmaticsUsageChannel): string {
  switch (channel) {
    case 'rt_standard':
      return 'rt_standard';
    case 'rt_enhanced':
      return 'rt_enhanced';
    case 'batch_standard':
      return 'batch_standard';
    case 'batch_enhanced':
      return 'batch_enhanced';
  }
}

function portalBreakdownMaps(snapshots: readonly VendorBillingSnapshot[]) {
  const portal = snapshots
    .filter((s) => s.provider === 'speechmatics' && s.source === 'speechmatics_portal')
    .sort((a, b) => b.fetchedAt - a.fetchedAt)[0];
  const api = snapshots
    .filter((s) => s.provider === 'speechmatics' && s.source === 'speechmatics_api')
    .sort((a, b) => b.fetchedAt - a.fetchedAt)[0];

  const portalByChannel = new Map<string, { seconds: number; cost: number }>();
  if (portal?.usageBreakdown) {
    for (const row of portal.usageBreakdown) {
      portalByChannel.set(row.channel, {
        seconds: row.portalBillableSeconds ?? row.billableSeconds ?? 0,
        cost: row.portalCostUsd ?? 0,
      });
    }
  } else if (portal) {
    portalByChannel.set('total', {
      seconds: portal.billableSeconds ?? 0,
      cost: portal.reportedCostUsd ?? 0,
    });
  }

  const apiByChannel = new Map<string, { seconds: number; cost: number }>();
  if (api?.usageBreakdown?.length) {
    for (const row of api.usageBreakdown) {
      apiByChannel.set(row.channel, {
        seconds: row.vendorApiBillableSeconds ?? row.billableSeconds ?? 0,
        cost: row.vendorApiCostUsd ?? 0,
      });
    }
  } else if (api) {
    apiByChannel.set('total', {
      seconds: api.billableSeconds ?? 0,
      cost: api.reportedCostUsd ?? 0,
    });
  }

  return { portal, api, portalByChannel, apiByChannel };
}

export function buildInternalUsageBreakdown(
  rows: Array<{
    kind: string;
    channel?: string | null;
    eventCount: number;
    billableSeconds: number;
    inTokens: number;
    outTokens: number;
    estCostUsd: number;
  }>,
  rateCards: readonly ProviderRateCard[],
  accuracy: AccuracyMode = 'enhanced'
): VendorUsageBreakdownRow[] {
  const rates = makeRateLookup(rateCards);
  const out: VendorUsageBreakdownRow[] = [];

  for (const row of rows) {
    const provider = row.kind.startsWith('stt.') ? 'speechmatics' : 'assemblyai';
    const internalEstCostUsd = recomputeUsageRowCostUsd(row, rates, accuracy);
    const channel = resolveUsageRowChannel(row.kind, row.channel, accuracy) ?? row.kind;
    const label =
      CHANNEL_LABEL[channel] ??
      (row.kind === 'recap.complete'
        ? 'Recap LLM'
        : row.kind === 'chat.complete'
          ? 'Chat LLM'
          : row.kind === 'chat.cross_meeting.complete'
            ? 'Cross-meeting chat LLM'
            : (KIND_LABEL[row.kind] ?? row.kind));

    out.push({
      id: `internal_${channel}_${row.kind}`,
      label,
      provider,
      channel,
      billableSeconds: row.billableSeconds > 0 ? row.billableSeconds : null,
      inTokens: row.inTokens > 0 ? row.inTokens : null,
      outTokens: row.outTokens > 0 ? row.outTokens : null,
      eventCount: row.eventCount,
      internalEstCostUsd,
      vendorApiCostUsd: null,
      portalCostUsd: null,
    });
  }

  return out;
}

export function mergeSpeechmaticsBreakdownWithSnapshots(args: {
  internalRows: VendorUsageBreakdownRow[];
  snapshots: readonly VendorBillingSnapshot[];
  rateCards: readonly ProviderRateCard[];
}): VendorUsageBreakdownRow[] {
  const { portalByChannel, apiByChannel } = portalBreakdownMaps(args.snapshots);
  const rates = makeRateLookup(args.rateCards);

  const portalEntries: SpeechmaticsPortalBreakdownEntry[] = [];
  for (const [channel, data] of portalByChannel) {
    if (channel !== 'total') {
      portalEntries.push({
        channel: channel as SpeechmaticsUsageChannel,
        billableSeconds: data.seconds,
      });
    }
  }

  if (portalEntries.length > 0) {
    const merged: VendorUsageBreakdownRow[] = [];
    for (const entry of portalEntries) {
      const sku = skuForChannel(entry.channel);
      const api = apiByChannel.get(entry.channel);
      const internal = args.internalRows.find((r) => r.channel === sku);
      const portalCost = portalByChannel.get(entry.channel)?.cost ?? null;
      const portalSeconds = entry.billableSeconds;
      const vendorApiCostUsd =
        api?.cost ??
        (portalSeconds > 0 ? sttCostUsd(portalSeconds, rates('speechmatics', sku)) : null);
      merged.push({
        id: `sm_${entry.channel}`,
        label: CHANNEL_LABEL[entry.channel] ?? entry.channel,
        provider: 'speechmatics',
        channel: entry.channel,
        billableSeconds: internal?.billableSeconds ?? null,
        eventCount: internal?.eventCount ?? null,
        internalEstCostUsd: internal?.internalEstCostUsd ?? 0,
        vendorApiCostUsd,
        vendorApiBillableSeconds: api?.seconds ?? null,
        portalCostUsd: portalCost,
        portalBillableSeconds: portalSeconds,
      });
    }
    const llm = args.internalRows.filter((r) => r.provider === 'assemblyai');
    return [...merged, ...llm];
  }

  const internalSm = args.internalRows.filter((r) => r.provider === 'speechmatics');
  const apiTotal = apiByChannel.get('total');
  const portalTotal = portalByChannel.get('total');

  return args.internalRows.map((row) => {
    if (row.provider !== 'speechmatics') return row;
    return {
      ...row,
      vendorApiCostUsd: apiTotal && internalSm.length === 1 ? apiTotal.cost : row.vendorApiCostUsd,
      vendorApiBillableSeconds:
        apiTotal && internalSm.length === 1 ? apiTotal.seconds : row.vendorApiBillableSeconds,
      portalCostUsd: portalTotal && internalSm.length === 1 ? portalTotal.cost : row.portalCostUsd,
      portalBillableSeconds:
        portalTotal && internalSm.length === 1 ? portalTotal.seconds : row.portalBillableSeconds,
    };
  });
}

export function buildVendorCostSummary(args: {
  usageBreakdown: VendorUsageBreakdownRow[];
  snapshots: readonly VendorBillingSnapshot[];
}): {
  costSummary: import('@lumen/shared-contracts').VendorCostSummary;
} {
  const internalEstCostUsd = args.usageBreakdown.reduce((s, r) => s + r.internalEstCostUsd, 0);
  const internalSeconds = args.usageBreakdown.reduce((s, r) => s + (r.billableSeconds ?? 0), 0);

  const speechmaticsSnaps = args.snapshots.filter((s) => s.provider === 'speechmatics');
  const portalSnap = speechmaticsSnaps
    .filter((s) => s.source === 'speechmatics_portal')
    .sort((a, b) => b.fetchedAt - a.fetchedAt)[0];
  const apiSnap = speechmaticsSnaps
    .filter((s) => s.source === 'speechmatics_api')
    .sort((a, b) => b.fetchedAt - a.fetchedAt)[0];

  const portalInvoiceCostUsd = portalSnap?.reportedCostUsd ?? null;
  const portalBillableHours =
    portalSnap?.billableSeconds != null ? portalSnap.billableSeconds / 3600 : null;
  const vendorApiEstCostUsd = apiSnap?.reportedCostUsd ?? null;
  const vendorApiBillableHours =
    apiSnap?.billableSeconds != null ? apiSnap.billableSeconds / 3600 : null;

  const internalHours = internalSeconds / 3600;
  let ledgerCoverageNote = 'Internal ledger counts usage ingested from managed Lumen clients only.';
  if (
    portalBillableHours != null &&
    portalBillableHours > 0 &&
    internalHours < portalBillableHours * 0.5
  ) {
    ledgerCoverageNote +=
      ' Portal hours are much higher — likely includes usage outside Lumen (direct API, portal tests, or pre-tracking activity). Record a portal snapshot after selecting the matching period.';
  } else if (
    vendorApiBillableHours != null &&
    vendorApiBillableHours > 0 &&
    internalHours < vendorApiBillableHours * 0.5
  ) {
    ledgerCoverageNote +=
      ' Speechmatics usage API totals exceed managed ingest — batch API may exclude realtime; enter portal invoice for full picture.';
  }

  return {
    costSummary: {
      internalEstCostUsd,
      vendorApiEstCostUsd,
      portalInvoiceCostUsd,
      internalBillableHours: internalHours,
      vendorApiBillableHours,
      portalBillableHours,
      ledgerCoverageNote,
    },
  };
}

export function portalBreakdownRowsFromEntries(
  entries: readonly SpeechmaticsPortalBreakdownEntry[],
  totalReportedCostUsd: number
): VendorUsageBreakdownRow[] {
  const totalSeconds = entries.reduce((s, e) => s + e.billableSeconds, 0);
  return entries.map((entry) => {
    const portalCostUsd =
      totalSeconds > 0 ? (totalReportedCostUsd * entry.billableSeconds) / totalSeconds : 0;
    return {
      id: `portal_${entry.channel}`,
      label: CHANNEL_LABEL[entry.channel] ?? entry.channel,
      provider: 'speechmatics' as const,
      channel: entry.channel,
      billableSeconds: entry.billableSeconds,
      eventCount: entry.jobCount ?? null,
      internalEstCostUsd: 0,
      vendorApiCostUsd: null,
      portalCostUsd,
      portalBillableSeconds: entry.billableSeconds,
    };
  });
}

export function splitInternalLiveSttByAccuracy(
  streamRow: VendorUsageBreakdownRow | undefined,
  standardFraction: number,
  rates: RateLookup
): VendorUsageBreakdownRow[] {
  if (!streamRow || (streamRow.billableSeconds ?? 0) <= 0) return [];
  const totalSeconds = streamRow.billableSeconds ?? 0;
  const stdSeconds = Math.round(totalSeconds * standardFraction);
  const enhSeconds = Math.max(0, totalSeconds - stdSeconds);
  const rows: VendorUsageBreakdownRow[] = [];
  if (stdSeconds > 0) {
    rows.push({
      id: 'internal_rt_standard',
      label: 'Live STT · Standard (est. split)',
      provider: 'speechmatics',
      channel: 'rt_standard',
      billableSeconds: stdSeconds,
      eventCount: streamRow.eventCount,
      internalEstCostUsd: sttCostUsd(stdSeconds, rates('speechmatics', 'rt_standard')),
      vendorApiCostUsd: null,
      portalCostUsd: null,
    });
  }
  if (enhSeconds > 0) {
    rows.push({
      id: 'internal_rt_enhanced',
      label: 'Live STT · Enhanced (est. split)',
      provider: 'speechmatics',
      channel: 'rt_enhanced',
      billableSeconds: enhSeconds,
      eventCount: streamRow.eventCount,
      internalEstCostUsd: sttCostUsd(enhSeconds, rates('speechmatics', 'rt_enhanced')),
      vendorApiCostUsd: null,
      portalCostUsd: null,
    });
  }
  return rows;
}
