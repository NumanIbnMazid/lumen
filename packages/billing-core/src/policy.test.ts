import type {
  EntitlementSnapshot,
  PlanRevision,
  ProviderRateCard,
  Subscription,
} from '@lumen/shared-contracts';
import { describe, expect, it } from 'vitest';
import { DEFAULT_PLAN_REVISIONS, SEED_RATE_CARDS, makeRateLookup } from './catalog.js';
import { mergeEffectiveConfig } from './config-merge.js';
import { detectDrift, estimateRevisionCogsUsd, revisionMarginImpact } from './drift.js';
import {
  migrationAdvice,
  resolveSubscriptionRevision,
  selectDefaultRevision,
} from './grandfather.js';
import {
  canConsumeAiCredits,
  canContinueLiveSession,
  canStartLiveSession,
  checkFeature,
  isSnapshotUsable,
} from './quota.js';

const NOW = 1_700_000_000_000;

function must<T>(value: T | undefined): T {
  if (value === undefined) throw new Error('expected a defined value in test fixture');
  return value;
}

function snapshot(overrides: Partial<EntitlementSnapshot> = {}): EntitlementSnapshot {
  return {
    userId: 'user_1',
    planSlug: 'pro',
    planRevisionId: 'rev_pro_1',
    status: 'active',
    includedMinutes: 1200,
    minutesUsed: 100,
    minutesRemaining: 1100,
    aiCredits: 6000,
    aiCreditsUsed: 10,
    aiCreditsRemaining: 5990,
    concurrencyLimit: 2,
    byokEnabled: false,
    features: {
      aiAssistant: true,
      batchReprocess: true,
      cloudSync: true,
      export: true,
      teamAdmin: false,
    },
    periodEnd: NOW + 30 * 86_400_000,
    issuedAt: NOW,
    expiresAt: NOW + 7 * 86_400_000,
    ...overrides,
  };
}

describe('canStartLiveSession', () => {
  it('allows an active tenant with quota and free concurrency', () => {
    const d = canStartLiveSession(snapshot(), 0, NOW);
    expect(d.allow).toBe(true);
    expect(d.level).toBe('ok');
  });

  it('blocks when minutes exhausted', () => {
    const d = canStartLiveSession(snapshot({ minutesRemaining: 0 }), 0, NOW);
    expect(d.allow).toBe(false);
    expect(d.reason).toBe('minutes_exhausted');
  });

  it('blocks at concurrency limit', () => {
    const d = canStartLiveSession(snapshot(), 2, NOW);
    expect(d.reason).toBe('concurrency_limit');
  });

  it('blocks an inactive (past_due) subscription', () => {
    const d = canStartLiveSession(snapshot({ status: 'past_due' }), 0, NOW);
    expect(d.reason).toBe('subscription_inactive');
  });

  it('warns when remaining is near the cap', () => {
    const d = canStartLiveSession(snapshot({ minutesRemaining: 100 }), 0, NOW);
    expect(d.allow).toBe(true);
    expect(d.level).toBe('warn');
    expect(d.reason).toBe('near_minutes_cap');
  });

  it('blocks when the cached snapshot grace expired', () => {
    const d = canStartLiveSession(snapshot(), 0, NOW + 8 * 86_400_000);
    expect(d.reason).toBe('snapshot_expired');
  });
});

describe('canContinueLiveSession', () => {
  it('allows while billable seconds stay within remaining minutes', () => {
    const d = canContinueLiveSession(snapshot({ minutesRemaining: 9 }), 479, NOW);
    expect(d.allow).toBe(true);
  });

  it('blocks once billable seconds exceed remaining minutes', () => {
    const d = canContinueLiveSession(snapshot({ minutesRemaining: 9 }), 540, NOW);
    expect(d.allow).toBe(false);
    expect(d.reason).toBe('minutes_exhausted');
  });

  it('blocks a long session that started with partial quota', () => {
    const d = canContinueLiveSession(snapshot({ minutesRemaining: 9 }), 12 * 60, NOW);
    expect(d.allow).toBe(false);
    expect(d.reason).toBe('minutes_exhausted');
  });
});

describe('canConsumeAiCredits', () => {
  it('allows within balance', () => {
    expect(canConsumeAiCredits(snapshot(), 8, NOW).allow).toBe(true);
  });

  it('blocks when over balance', () => {
    const d = canConsumeAiCredits(snapshot({ aiCreditsRemaining: 5 }), 8, NOW);
    expect(d.allow).toBe(false);
    expect(d.reason).toBe('credits_exhausted');
  });

  it('warns near the credit cap', () => {
    const d = canConsumeAiCredits(snapshot({ aiCreditsRemaining: 905 }), 5, NOW);
    expect(d.level).toBe('warn');
  });
});

describe('checkFeature + isSnapshotUsable', () => {
  it('gates a feature not in plan', () => {
    expect(
      checkFeature(
        snapshot({ features: { ...snapshot().features, teamAdmin: false } }),
        'teamAdmin'
      ).allow
    ).toBe(false);
  });

  it('honours offline grace window', () => {
    expect(isSnapshotUsable(snapshot(), NOW)).toBe(true);
    expect(isSnapshotUsable(snapshot(), NOW + 8 * 86_400_000)).toBe(false);
  });
});

describe('grandfathering', () => {
  const byId = new Map<string, PlanRevision>(DEFAULT_PLAN_REVISIONS.map((r) => [r.id, r]));

  it('selects the highest public revision for a slug', () => {
    const r = selectDefaultRevision(DEFAULT_PLAN_REVISIONS, 'pro', NOW);
    expect(r?.id).toBe('rev_pro_1');
  });

  it('does not select a private trial plan as a public default', () => {
    expect(selectDefaultRevision(DEFAULT_PLAN_REVISIONS, 'trial', NOW)).toBeUndefined();
  });

  it('serves an existing subscription its pinned revision', () => {
    const sub: Subscription = {
      id: 'sub_1',
      userId: 'user_1',
      orgId: null,
      paddleSubscriptionId: 'pad',
      paddleCustomerId: null,
      status: 'active',
      planRevisionId: 'rev_pro_1',
      currentPeriodEnd: NOW,
      createdAt: NOW,
      canceledAt: null,
    };
    expect(resolveSubscriptionRevision(sub, byId)?.id).toBe('rev_pro_1');
  });

  it('advises migration only when a newer revision exists, applied at renewal', () => {
    const proV2: PlanRevision = {
      ...must(DEFAULT_PLAN_REVISIONS[2]),
      id: 'rev_pro_2',
      version: 2,
      priceUsd: 34,
    };
    const revisions = [...DEFAULT_PLAN_REVISIONS, proV2];
    const byId2 = new Map(revisions.map((r) => [r.id, r]));
    const sub: Subscription = {
      id: 'sub_1',
      userId: 'user_1',
      orgId: null,
      paddleSubscriptionId: 'pad',
      paddleCustomerId: null,
      status: 'active',
      planRevisionId: 'rev_pro_1',
      currentPeriodEnd: NOW,
      createdAt: NOW,
      canceledAt: null,
    };
    const advice = migrationAdvice(sub, revisions, byId2, NOW);
    expect(advice.newerRevisionAvailable).toBe(true);
    expect(advice.targetRevisionId).toBe('rev_pro_2');
    expect(advice.applyAt).toBe('next_renewal');
  });
});

describe('provider drift + margin impact', () => {
  it('ignores sub-threshold change', () => {
    const c = must(SEED_RATE_CARDS[0]); // rt_enhanced 0.56
    expect(detectDrift({ card: c, observedUnitCostUsd: 0.57 })).toBeNull();
  });

  it('flags a 10%+ increase', () => {
    const c = must(SEED_RATE_CARDS[0]);
    const d = detectDrift({ card: c, observedUnitCostUsd: 0.62 });
    expect(d).not.toBeNull();
    expect(d?.deltaFraction).toBeGreaterThan(0.1);
  });

  it('shows margin erosion when enhanced rate rises', () => {
    const pro = must(DEFAULT_PLAN_REVISIONS.find((r) => r.planSlug === 'pro'));
    const before = makeRateLookup(SEED_RATE_CARDS);
    const hiked: ProviderRateCard[] = SEED_RATE_CARDS.map((c) =>
      c.sku === 'rt_enhanced' ? { ...c, unitCostUsd: 0.84 } : c
    );
    const after = makeRateLookup(hiked);
    const impact = revisionMarginImpact(pro, before, after);
    expect(impact.marginDeltaFraction).toBeLessThan(0);
    expect(estimateRevisionCogsUsd(pro, after)).toBeGreaterThan(
      estimateRevisionCogsUsd(pro, before)
    );
  });

  it('costs the ROUTED vendor when vendorFor is supplied (LUM-0061 vendor-aware COGS)', () => {
    const pro = must(DEFAULT_PLAN_REVISIONS.find((r) => r.planSlug === 'pro'));
    // A rate table with a cheaper 'soniox' vendor alongside the seeded speechmatics cards.
    const withSoniox: ProviderRateCard[] = [
      ...SEED_RATE_CARDS,
      ...SEED_RATE_CARDS.filter((c) => c.provider === 'speechmatics').map((c) => ({
        ...c,
        provider: 'soniox' as const,
        unitCostUsd: c.unitCostUsd * 0.5, // half the speechmatics rate
      })),
    ];
    const rates = makeRateLookup(withSoniox);
    const atSpeechmatics = estimateRevisionCogsUsd(pro, rates); // default vendor
    const atSoniox = estimateRevisionCogsUsd(pro, rates, () => 'soniox');
    // Routing to the cheaper vendor lowers COGS — proves it costs the routed vendor,
    // not the hardcoded 'speechmatics'.
    expect(atSoniox).toBeLessThan(atSpeechmatics);
  });
});

describe('config merge', () => {
  const pro = must(DEFAULT_PLAN_REVISIONS.find((r) => r.planSlug === 'pro')).technical;
  const starter = must(DEFAULT_PLAN_REVISIONS.find((r) => r.planSlug === 'starter')).technical;

  it('lets a user pick an allowed, unlocked accuracy on Pro', () => {
    const eff = mergeEffectiveConfig({ plan: pro, userOverride: { liveAccuracy: 'standard' } });
    expect(eff.liveAccuracy.value).toBe('standard');
  });

  it('ignores a user override on a locked field (Starter)', () => {
    const eff = mergeEffectiveConfig({ plan: starter, userOverride: { liveAccuracy: 'enhanced' } });
    expect(eff.liveAccuracy.value).toBe('standard');
  });

  it('global default overrides the plan model', () => {
    const eff = mergeEffectiveConfig({ plan: pro, global: { recapModel: 'gpt-5-mini' } });
    expect(eff.recapModel).toBe('gpt-5-mini');
  });

  it('uses local identity by default and preserves explicit vendor rollback', () => {
    expect(mergeEffectiveConfig({ plan: pro }).speakerIdentitySource).toBe('local');
    expect(
      mergeEffectiveConfig({ plan: pro, global: { speakerIdentitySource: 'vendor' } })
        .speakerIdentitySource
    ).toBe('vendor');
    expect(
      mergeEffectiveConfig({
        plan: pro,
        global: { speakerIdentitySource: 'local' },
        userOverride: { speakerIdentitySource: 'vendor' },
      }).speakerIdentitySource
    ).toBe('vendor');
  });

  it('rejects an out-of-allowed-set override', () => {
    const eff = mergeEffectiveConfig({ plan: pro, userOverride: { region: 'au1' } });
    // region is locked in the seed profile, so override is ignored.
    expect(eff.region.value).toBe('eu1');
  });
});
