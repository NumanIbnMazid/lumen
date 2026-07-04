import { z } from 'zod';
import { Count, EpochMs, UsdAmount } from './primitives.js';
import { VendorId } from './vendor-routing.js';

/**
 * Vendor cost catalogue. Drives COGS/margin math and the price-drift detector.
 * There is no official pricing API for these vendors, so cards are seeded
 * manually and reconciled against a reference catalogue by a scheduled job.
 */
export const PROVIDERS = ['speechmatics', 'assemblyai'] as const;
export const Provider = z.enum(PROVIDERS);
export type Provider = z.infer<typeof Provider>;

/**
 * SKU identifiers we track. Speechmatics STT modalities plus a free-form
 * `llm:<model>` namespace for AssemblyAI LLM Gateway pass-through models.
 */
export const RateUnit = z.enum(['hour', 'mtok_in', 'mtok_out']);
export type RateUnit = z.infer<typeof RateUnit>;

export const ProviderRateCard = z.object({
  id: z.string().min(1),
  provider: VendorId,
  /** e.g. "rt_enhanced", "rt_standard", "batch_enhanced", "llm:gpt-5-nano". */
  sku: z.string().min(1),
  unit: RateUnit,
  unitCostUsd: UsdAmount,
  effectiveFrom: EpochMs,
  /** Where the figure came from: "pricing-page", "invoice", "manual". */
  source: z.string().min(1),
  /** When an operator last confirmed this figure. */
  verifiedAt: EpochMs,
});
export type ProviderRateCard = z.infer<typeof ProviderRateCard>;

export const PRICING_ALERT_STATUSES = ['pending', 'approved', 'dismissed'] as const;
export const PricingAlertStatus = z.enum(PRICING_ALERT_STATUSES);
export type PricingAlertStatus = z.infer<typeof PricingAlertStatus>;

/** Raised when observed vendor cost drifts beyond threshold from the card. */
export const PricingAlert = z.object({
  id: z.string().min(1),
  provider: VendorId,
  sku: z.string().min(1),
  unit: RateUnit,
  previousUnitCostUsd: UsdAmount,
  observedUnitCostUsd: UsdAmount,
  /** Signed fractional change, e.g. +0.12 = 12% increase. */
  deltaFraction: z.number(),
  status: PricingAlertStatus,
  detectedAt: EpochMs,
  referenceSource: z.string().min(1).optional(),
});
export type PricingAlert = z.infer<typeof PricingAlert>;

/** Last automated pricing monitor run (admin dashboard status strip). */
export const PricingMonitorStatus = z.object({
  lastRunAt: EpochMs.nullable(),
  intervalMs: Count,
  referenceSource: z.string().min(1),
  cardsChecked: Count,
  pendingAlertCount: Count,
  driftsDetectedLastRun: Count,
});
export type PricingMonitorStatus = z.infer<typeof PricingMonitorStatus>;
