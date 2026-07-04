import { z } from 'zod';
import {
  VendorBillingCycleRow,
  VendorUsageKindBreakdown,
  VendorUsageProviderSummary,
} from './admin.js';
import { Count, EpochMs, UsdAmount } from './primitives.js';
import { Provider } from './providers.js';
import { VendorUsagePeriodMode } from './vendor-period.js';

export const SPEECHMATICS_USAGE_CHANNELS = [
  'rt_standard',
  'rt_enhanced',
  'batch_standard',
  'batch_enhanced',
] as const;
export const SpeechmaticsUsageChannel = z.enum(SPEECHMATICS_USAGE_CHANNELS);
export type SpeechmaticsUsageChannel = z.infer<typeof SpeechmaticsUsageChannel>;

export const VendorUsageBreakdownRow = z.object({
  id: z.string().min(1),
  label: z.string().min(1),
  provider: Provider,
  /** Logical channel (rt_enhanced, recap, chat, …). */
  channel: z.string().min(1),
  billableSeconds: Count.nullable().optional(),
  inTokens: Count.nullable().optional(),
  outTokens: Count.nullable().optional(),
  eventCount: Count.nullable().optional(),
  internalEstCostUsd: UsdAmount,
  vendorApiCostUsd: UsdAmount.nullable(),
  vendorApiBillableSeconds: Count.nullable().optional(),
  portalCostUsd: UsdAmount.nullable(),
  portalBillableSeconds: Count.nullable().optional(),
});
export type VendorUsageBreakdownRow = z.infer<typeof VendorUsageBreakdownRow>;

export const VendorCostSummary = z.object({
  internalEstCostUsd: UsdAmount,
  vendorApiEstCostUsd: UsdAmount.nullable(),
  portalInvoiceCostUsd: UsdAmount.nullable(),
  internalBillableHours: z.number().nonnegative(),
  vendorApiBillableHours: z.number().nonnegative().nullable(),
  portalBillableHours: z.number().nonnegative().nullable(),
  ledgerCoverageNote: z.string(),
});
export type VendorCostSummary = z.infer<typeof VendorCostSummary>;

export const SpeechmaticsPortalBreakdownEntry = z.object({
  channel: SpeechmaticsUsageChannel,
  billableSeconds: Count,
  jobCount: Count.optional(),
});
export type SpeechmaticsPortalBreakdownEntry = z.infer<typeof SpeechmaticsPortalBreakdownEntry>;

export const ManualSpeechmaticsPortalSnapshotRequest = z.object({
  reportedCostUsd: UsdAmount,
  billableSeconds: Count,
  breakdown: z.array(SpeechmaticsPortalBreakdownEntry).optional(),
  periodStart: EpochMs.optional(),
  periodEnd: EpochMs.optional(),
});
export type ManualSpeechmaticsPortalSnapshotRequest = z.infer<
  typeof ManualSpeechmaticsPortalSnapshotRequest
>;

/** Per-provider reconciliation between internal ledger and vendor-reported usage. */
export const VendorReconciliationRow = z.object({
  provider: Provider,
  internalEstCostUsd: UsdAmount,
  internalBillableHours: z.number().nonnegative(),
  internalInTokens: Count,
  internalOutTokens: Count,
  /** Null when vendor has no programmatic billing API (AssemblyAI) or sync not run. */
  vendorReportedCostUsd: UsdAmount.nullable(),
  vendorReportedHours: z.number().nonnegative().nullable(),
  /** Speechmatics portal invoice (manual entry). */
  portalReportedCostUsd: UsdAmount.nullable(),
  portalReportedHours: z.number().nonnegative().nullable(),
  vendorSource: z.enum([
    'speechmatics_api',
    'manual',
    'speechmatics_portal',
    'unavailable',
    'not_synced',
  ]),
  /** internal − vendor reported cost; positive = we estimate less than vendor bills. */
  deltaCostUsd: z.number(),
  deltaFraction: z.number().nullable(),
  lastSyncedAt: EpochMs.nullable(),
  note: z.string().optional(),
});
export type VendorReconciliationRow = z.infer<typeof VendorReconciliationRow>;

export const VendorBillingSnapshot = z.object({
  id: z.string().min(1),
  provider: Provider,
  periodStart: EpochMs,
  periodEnd: EpochMs,
  billableSeconds: Count.nullable(),
  inTokens: Count.nullable(),
  outTokens: Count.nullable(),
  reportedCostUsd: UsdAmount.nullable(),
  source: z.enum(['speechmatics_api', 'manual', 'speechmatics_portal']),
  fetchedAt: EpochMs,
  /** Portal/API SKU split (Speechmatics) or model split when recorded manually. */
  usageBreakdown: z.array(VendorUsageBreakdownRow).optional(),
});
export type VendorBillingSnapshot = z.infer<typeof VendorBillingSnapshot>;

export const ManualVendorSnapshotRequest = z.object({
  provider: z.enum(['assemblyai']),
  reportedCostUsd: UsdAmount,
  billableSeconds: Count.optional(),
  inTokens: Count.optional(),
  outTokens: Count.optional(),
  periodStart: EpochMs.optional(),
  periodEnd: EpochMs.optional(),
});
export type ManualVendorSnapshotRequest = z.infer<typeof ManualVendorSnapshotRequest>;

/** Extended vendor ops summary (Phase 2). */
export const VendorUsageSummaryExtended = z.object({
  periodStart: EpochMs,
  periodEnd: EpochMs,
  generatedAt: EpochMs,
  byKind: z.array(VendorUsageKindBreakdown),
  byProvider: z.array(VendorUsageProviderSummary),
  activeSubscriptions: z.array(VendorBillingCycleRow),
  totalEstCostUsd: UsdAmount,
  reconciliation: z.array(VendorReconciliationRow),
  lastVendorSyncAt: EpochMs.nullable(),
  speechmaticsBillingNote: z.string(),
  note: z.string(),
  periodMode: VendorUsagePeriodMode,
  periodLabel: z.string(),
  periodDescription: z.string(),
  speechmaticsPortalHint: z.string(),
  costSummary: VendorCostSummary,
  usageBreakdown: z.array(VendorUsageBreakdownRow),
});
export type VendorUsageSummaryExtended = z.infer<typeof VendorUsageSummaryExtended>;
