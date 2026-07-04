import {
  type RateCardComparisonRow,
  VENDOR_PRICING_REFERENCE,
  type VendorPriceObservation,
  buildRateCardComparisons,
  scanRateCardsForDrift,
} from '@lumen/billing-core';
import type { PricingAlert } from '@lumen/shared-contracts';
import type { ControlPlaneStore } from '../db/port.js';

const DEFAULT_INTERVAL_MS = 86_400_000;

/** Load vendor reference prices from a remote JSON feed or the built-in catalogue. */
export async function fetchVendorReferencePricing(): Promise<{
  observations: VendorPriceObservation[];
  source: string;
}> {
  const url = process.env.LUMEN_VENDOR_PRICING_URL?.trim();
  if (url) {
    try {
      const resp = await fetch(url, { signal: AbortSignal.timeout(15_000) });
      if (resp.ok) {
        const json = (await resp.json()) as { observations?: VendorPriceObservation[] };
        if (Array.isArray(json.observations) && json.observations.length > 0) {
          return { observations: json.observations, source: url };
        }
      }
    } catch (err) {
      console.warn('[pricing-monitor] remote feed failed, using built-in catalogue:', err);
    }
  }
  return { observations: [...VENDOR_PRICING_REFERENCE], source: 'billing-core/catalogue' };
}

export interface PricingMonitorRunResult {
  checkedAt: number;
  referenceSource: string;
  cardsChecked: number;
  newAlerts: PricingAlert[];
  pendingTotal: number;
  report: RateCardComparisonRow[];
}

export async function buildPricingMonitorReport(
  store: ControlPlaneStore,
  thresholdFraction?: number
): Promise<{ referenceSource: string; report: RateCardComparisonRow[] }> {
  const { observations, source } = await fetchVendorReferencePricing();
  const cards = await store.listRateCards();
  return {
    referenceSource: source,
    report: buildRateCardComparisons(cards, observations, thresholdFraction),
  };
}

function alertKey(provider: string, sku: string, unit: string): string {
  return `${provider}:${sku}:${unit}`;
}

/** Compare stored rate cards to reference prices; open inbox alerts for new drift. */
export async function runPricingMonitor(
  store: ControlPlaneStore,
  now: () => number,
  thresholdFraction?: number
): Promise<PricingMonitorRunResult> {
  const { observations, source } = await fetchVendorReferencePricing();
  const cards = await store.listRateCards();
  const drifts = scanRateCardsForDrift(cards, observations, thresholdFraction);

  const existing = await store.listPricingAlerts();
  const openKeys = new Set(
    existing.filter((a) => a.status === 'pending').map((a) => alertKey(a.provider, a.sku, a.unit))
  );

  const newAlerts: PricingAlert[] = [];
  for (const drift of drifts) {
    const key = alertKey(drift.provider, drift.sku, drift.unit);
    if (openKeys.has(key)) continue;
    const alert: PricingAlert = {
      id: `pa_${drift.provider}_${drift.sku}_${drift.unit}_${now()}`,
      provider: drift.provider,
      sku: drift.sku,
      unit: drift.unit,
      previousUnitCostUsd: drift.previousUnitCostUsd,
      observedUnitCostUsd: drift.observedUnitCostUsd,
      deltaFraction: drift.deltaFraction,
      status: 'pending',
      detectedAt: now(),
      referenceSource: source,
    };
    await store.upsertPricingAlert(alert);
    newAlerts.push(alert);
    openKeys.add(key);
  }

  const checkedAt = now();
  await store.setPricingMonitorLastRun(checkedAt, {
    cardsChecked: observations.length,
    driftsDetected: drifts.length,
    referenceSource: source,
  });

  const status = await store.getPricingMonitorStatus();
  return {
    checkedAt,
    referenceSource: source,
    cardsChecked: observations.length,
    newAlerts,
    pendingTotal: status.pendingAlertCount,
    report: buildRateCardComparisons(cards, observations, thresholdFraction),
  };
}

export function pricingMonitorIntervalMs(): number {
  const raw = process.env.LUMEN_PRICING_MONITOR_INTERVAL_MS;
  if (!raw) return DEFAULT_INTERVAL_MS;
  const n = Number.parseInt(raw, 10);
  return Number.isFinite(n) && n >= 60_000 ? n : DEFAULT_INTERVAL_MS;
}

export function startPricingMonitorScheduler(
  store: ControlPlaneStore,
  now: () => number
): () => void {
  const intervalMs = pricingMonitorIntervalMs();
  if (store instanceof Object && 'setPricingMonitorIntervalMs' in store) {
    (store as { setPricingMonitorIntervalMs: (ms: number) => void }).setPricingMonitorIntervalMs(
      intervalMs
    );
  }

  const tick = () => {
    runPricingMonitor(store, now).catch((err) => {
      console.error('[pricing-monitor] scheduled run failed:', err);
    });
  };

  // Initial run shortly after boot, then on interval.
  const bootTimer = setTimeout(tick, 10_000);
  const interval = setInterval(tick, intervalMs);

  return () => {
    clearTimeout(bootTimer);
    clearInterval(interval);
  };
}
