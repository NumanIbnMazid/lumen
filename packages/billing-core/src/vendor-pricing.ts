import type { ProviderRateCard, RateUnit, VendorId } from '@lumen/shared-contracts';
import { type DetectedDrift, detectDrift } from './drift.js';

/**
 * Observed vendor list price from a pricing page, invoice sample, or remote JSON
 * feed. The pricing monitor compares these figures against stored rate cards.
 */
export interface VendorPriceObservation {
  provider: VendorId;
  sku: string;
  unit: RateUnit;
  unitCostUsd: number;
  /** Human label, e.g. "Real-time · Enhanced accuracy". */
  label: string;
  source: string;
  sourceUrl?: string;
}

/**
 * Canonical Speechmatics + AssemblyAI list prices (USD, June 2026).
 * Speechmatics Pro tier bills per second at the hourly equivalent below.
 * @see https://www.speechmatics.com/pricing
 */
export const VENDOR_PRICING_REFERENCE: readonly VendorPriceObservation[] = [
  obs(
    'speechmatics',
    'rt_enhanced',
    'hour',
    0.56,
    'Real-time · Enhanced accuracy',
    'speechmatics.com/pricing',
    'https://www.speechmatics.com/pricing'
  ),
  obs(
    'speechmatics',
    'rt_standard',
    'hour',
    0.24,
    'Real-time · Standard accuracy',
    'speechmatics.com/pricing',
    'https://www.speechmatics.com/pricing'
  ),
  obs(
    'speechmatics',
    'batch_enhanced',
    'hour',
    0.4,
    'Batch · Enhanced accuracy',
    'speechmatics.com/pricing',
    'https://www.speechmatics.com/pricing'
  ),
  obs(
    'speechmatics',
    'batch_standard',
    'hour',
    0.24,
    'Batch · Standard accuracy',
    'speechmatics.com/pricing',
    'https://www.speechmatics.com/pricing'
  ),
  obs(
    'assemblyai',
    'llm:gpt-5-nano',
    'mtok_in',
    0.05,
    'LLM Gateway · gpt-5-nano (input)',
    'assemblyai.com/pricing',
    'https://www.assemblyai.com/pricing'
  ),
  obs(
    'assemblyai',
    'llm:gpt-5-nano',
    'mtok_out',
    0.4,
    'LLM Gateway · gpt-5-nano (output)',
    'assemblyai.com/pricing',
    'https://www.assemblyai.com/pricing'
  ),
  obs(
    'assemblyai',
    'llm:gemini-2.5-flash-lite',
    'mtok_in',
    0.1,
    'LLM Gateway · gemini-2.5-flash-lite (input)',
    'assemblyai.com/pricing',
    'https://www.assemblyai.com/pricing'
  ),
  obs(
    'assemblyai',
    'llm:gemini-2.5-flash-lite',
    'mtok_out',
    0.4,
    'LLM Gateway · gemini-2.5-flash-lite (output)',
    'assemblyai.com/pricing',
    'https://www.assemblyai.com/pricing'
  ),
  // Soniox is single-tier real-time pricing (no standard/enhanced split); both
  // SKUs reference the same published rate (LUM-0062 managed relay vendor).
  obs(
    'soniox',
    'rt_enhanced',
    'hour',
    0.12,
    'Real-time (relay)',
    'soniox.com/pricing',
    'https://soniox.com/pricing/'
  ),
  obs(
    'soniox',
    'rt_standard',
    'hour',
    0.12,
    'Real-time (relay)',
    'soniox.com/pricing',
    'https://soniox.com/pricing/'
  ),
  obs(
    'elevenlabs',
    'rt_enhanced',
    'hour',
    0.39,
    'Scribe v2 Realtime · standard API',
    'elevenlabs.io/pricing/api',
    'https://elevenlabs.io/pricing/api'
  ),
  obs(
    'elevenlabs',
    'rt_standard',
    'hour',
    0.39,
    'Scribe v2 Realtime · standard API',
    'elevenlabs.io/pricing/api',
    'https://elevenlabs.io/pricing/api'
  ),
];

function obs(
  provider: VendorId,
  sku: string,
  unit: RateUnit,
  unitCostUsd: number,
  label: string,
  source: string,
  sourceUrl?: string
): VendorPriceObservation {
  return {
    provider,
    sku,
    unit,
    unitCostUsd,
    label,
    source,
    ...(sourceUrl ? { sourceUrl } : {}),
  };
}

/** Compare every stored rate card against the reference catalogue. */
export function scanRateCardsForDrift(
  cards: readonly ProviderRateCard[],
  reference: readonly VendorPriceObservation[],
  thresholdFraction?: number
): DetectedDrift[] {
  const out: DetectedDrift[] = [];
  for (const ref of reference) {
    const card = cards.find(
      (c) => c.provider === ref.provider && c.sku === ref.sku && c.unit === ref.unit
    );
    if (!card) continue;
    const drift = detectDrift({
      card,
      observedUnitCostUsd: ref.unitCostUsd,
      ...(thresholdFraction !== undefined ? { thresholdFraction } : {}),
    });
    if (drift) out.push(drift);
  }
  return out;
}

/** Lookup a human label for a (provider, sku, unit) triple. */
export function vendorPriceLabel(provider: VendorId, sku: string, unit: RateUnit): string {
  const hit = VENDOR_PRICING_REFERENCE.find(
    (r) => r.provider === provider && r.sku === sku && r.unit === unit
  );
  return hit?.label ?? `${provider} / ${sku}`;
}
