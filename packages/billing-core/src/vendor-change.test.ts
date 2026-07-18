import type { PlanRevision, ProviderRateCard } from '@lumen/shared-contracts';
import { describe, expect, it } from 'vitest';
import { SEED_RATE_CARDS } from './catalog.js';
import { previewVendorChangeSideEffects } from './vendor-change.js';

const revision: PlanRevision = {
  id: 'rev_pro_1',
  planSlug: 'pro',
  version: 1,
  displayName: 'Pro',
  priceUsd: 29,
  billingInterval: 'month',
  includedMinutes: 1200,
  aiCredits: 6000,
  overageUsdPerHour: 0.9,
  concurrencyLimit: 2,
  features: {
    aiAssistant: true,
    batchReprocess: true,
    cloudSync: true,
    export: true,
    teamAdmin: false,
  },
  technical: {
    region: { value: 'eu1', locked: true },
    liveAccuracy: { value: 'enhanced', locked: true },
    batchAccuracy: { value: 'standard', locked: false, allowed: ['standard', 'enhanced'] },
    transcriptLatency: {
      value: 'balanced',
      locked: false,
      allowed: ['speed', 'balanced', 'accuracy'],
    },
    recapModel: 'gpt-5-nano',
    chatModel: 'gpt-5-nano',
    maxSpeakers: 8,
    speakerThreshold: 0.82,
    acousticMatchThreshold: 0.7,
    localContextAdvanceMs: 4000,
    speakerIdentitySource: 'vendor',
    sonioxEndpointing: {
      enabled: true,
      latencyAdjustmentLevel: 2,
      sensitivity: 0.3,
      maxDelayMs: 1500,
    },
    postMeetingBatchEnabled: true,
  },
  effectiveFrom: 1_800_000_000_000,
  isPublic: true,
  paddlePriceId: null,
};

describe('previewVendorChangeSideEffects', () => {
  it('blocks production routing when required rate cards are missing', () => {
    const preview = previewVendorChangeSideEffects({
      capability: 'stt.live',
      fromVendorId: 'speechmatics',
      toVendorId: 'soniox',
      requiredSkus: ['rt_multilingual'],
      rateCards: SEED_RATE_CARDS,
      revisions: [revision],
    });

    expect(preview).toMatchObject({
      capability: 'stt.live',
      fromVendorId: 'speechmatics',
      toVendorId: 'soniox',
      rateCardsResolved: false,
      missingRateCardSkus: ['rt_multilingual'],
      requiresPricingVerification: true,
      marginDeltaP50: 0,
    });
  });

  it('accepts open vendor rate cards and reports no pricing blocker', () => {
    const sonioxCard: ProviderRateCard = {
      id: 'rc_soniox_1',
      provider: 'soniox',
      sku: 'rt_multilingual',
      unit: 'hour',
      unitCostUsd: 0.18,
      effectiveFrom: 1_800_000_000_000,
      source: 'manual',
      verifiedAt: 1_800_000_000_000,
    };

    const preview = previewVendorChangeSideEffects({
      capability: 'stt.live',
      fromVendorId: 'speechmatics',
      toVendorId: 'soniox',
      requiredSkus: ['rt_multilingual'],
      rateCards: [...SEED_RATE_CARDS, sonioxCard],
      revisions: [revision],
      targetGrossMarginFraction: 0.4,
    });

    expect(preview.rateCardsResolved).toBe(true);
    expect(preview.requiresPricingVerification).toBe(false);
    expect(preview.missingRateCardSkus).toEqual([]);
  });

  it('reports a negative margin delta when the incoming vendor is fully priced and costlier', () => {
    // Clone Speechmatics live cards onto soniox at 3x cost so the incoming vendor
    // has every accuracy SKU the revision uses (rt_enhanced) — the swap should
    // actually move the margin down, not degrade to 0.
    const sonioxCards: ProviderRateCard[] = SEED_RATE_CARDS.filter(
      (c) => c.provider === 'speechmatics' && c.sku.startsWith('rt_')
    ).map((c) => ({
      ...c,
      id: `${c.id}_soniox`,
      provider: 'soniox',
      unitCostUsd: c.unitCostUsd * 3,
    }));

    const preview = previewVendorChangeSideEffects({
      capability: 'stt.live',
      fromVendorId: 'speechmatics',
      toVendorId: 'soniox',
      requiredSkus: ['rt_enhanced'],
      // Drop the real seeded soniox cards (LUM-0062) so this test's synthetic
      // 3x-cost cards are the ones `makeRateLookup`'s first-match resolves to.
      rateCards: [...SEED_RATE_CARDS.filter((c) => c.provider !== 'soniox'), ...sonioxCards],
      revisions: [revision],
      targetGrossMarginFraction: 0.4,
    });

    expect(preview.rateCardsResolved).toBe(true);
    expect(preview.requiresPricingVerification).toBe(false);
    // Costlier live vendor → lower gross margin → negative delta.
    expect(preview.marginDeltaP50).toBeLessThan(0);
    expect(preview.marginDeltaP95).toBeLessThan(0);
  });
});
