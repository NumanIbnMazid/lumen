import type { PlanFeatureFlags, PlanRevision } from '@lumen/shared-contracts';
import { formatUsd, minutesLabel } from './format.js';

/** A single feature row on a pricing card. */
export interface FeatureRowVM {
  label: string;
  included: boolean;
}

/** View-model for one pricing card on the landing page. */
export interface PricingCardVM {
  slug: string;
  name: string;
  priceUsd: number;
  priceLabel: string;
  intervalLabel: string;
  includedLabel: string;
  aiCreditsLabel: string;
  overageLabel: string | null;
  features: FeatureRowVM[];
  /** Which plan to visually emphasise (the value pick). */
  highlighted: boolean;
}

const FEATURE_LABELS: { key: keyof PlanFeatureFlags; label: string }[] = [
  { key: 'aiAssistant', label: 'Live AI assistant' },
  { key: 'batchReprocess', label: 'High-accuracy re-transcription' },
  { key: 'cloudSync', label: 'Cloud sync across devices' },
  { key: 'export', label: 'Export transcripts & summaries' },
  { key: 'teamAdmin', label: 'Team admin & pooled hours' },
];

function featureRows(features: PlanFeatureFlags): FeatureRowVM[] {
  return FEATURE_LABELS.map(({ key, label }) => ({ label, included: features[key] }));
}

/** Latest public revision per plan slug, cheapest-first. */
function latestPublicRevisions(revisions: readonly PlanRevision[]): PlanRevision[] {
  const bySlug = new Map<string, PlanRevision>();
  for (const r of revisions) {
    if (!r.isPublic) continue;
    const current = bySlug.get(r.planSlug);
    if (!current || r.version > current.version) bySlug.set(r.planSlug, r);
  }
  return [...bySlug.values()].sort((a, b) => a.priceUsd - b.priceUsd);
}

/**
 * Build the public pricing cards from plan revisions. The middle-priced plan is
 * highlighted as the recommended pick (a common conversion pattern).
 */
export function buildPricingCards(revisions: readonly PlanRevision[]): PricingCardVM[] {
  const plans = latestPublicRevisions(revisions).filter((r) => r.planSlug !== 'trial');
  const highlightIndex = plans.length >= 3 ? Math.floor(plans.length / 2) : -1;
  return plans.map((r, i) => ({
    slug: r.planSlug,
    name: r.displayName,
    priceUsd: r.priceUsd,
    priceLabel: r.priceUsd === 0 ? 'Free' : formatUsd(r.priceUsd, 0),
    intervalLabel: r.priceUsd === 0 ? '' : `/${r.billingInterval}`,
    includedLabel: `${minutesLabel(r.includedMinutes)} included`,
    aiCreditsLabel: `${r.aiCredits.toLocaleString()} AI credits`,
    overageLabel: r.overageUsdPerHour > 0 ? `then ${formatUsd(r.overageUsdPerHour)}/hr` : null,
    features: featureRows(r.features),
    highlighted: i === highlightIndex,
  }));
}
