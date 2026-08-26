import type {
  RoutingPolicyChange,
  Vendor,
  VendorChangeSideEffectPreview,
  VendorRoutingPolicy,
} from '@lumen/shared-contracts';
import { describe, expect, it } from 'vitest';
import {
  applyPrimarySwap,
  eligiblePrimaryVendors,
  hasOperationalRoutingChanges,
  operationalRoutingFingerprint,
  pendingPrimarySwaps,
  preparePolicyForSave,
  previewSummaryLine,
  reapplyPrimarySwapIntents,
  routingChainProblems,
  routingPolicyChangeSummaryLine,
} from './vendor-routing-edit.js';

function vendor(id: string, status: Vendor['status'], caps: Vendor['capabilities']): Vendor {
  return {
    id,
    displayName: id,
    status,
    capabilities: caps,
    regions: [],
    languages: [],
    supportsBengali: false,
    supportsCodeSwitching: false,
    authMode: 'temp-token',
    trainsOnCustomerData: false,
    updatedAt: 1,
  };
}

const policy: VendorRoutingPolicy = {
  version: 3,
  updatedAt: 1_000,
  routes: [
    {
      capability: 'stt.batch',
      primaryVendorId: 'speechmatics',
      fallbackVendorIds: [],
      selectors: [],
      failoverAfterConsecutiveErrors: 3,
      enabled: true,
    },
  ],
};
const batchRoute = policy.routes[0];
if (!batchRoute) throw new Error('test policy must contain stt.batch');

describe('vendor-routing-edit', () => {
  it('offers only active vendors that advertise the capability as primaries', () => {
    const vendors = [
      vendor('speechmatics', 'active', ['stt.batch']),
      vendor('assemblyai', 'active', ['stt.batch', 'llm.chat']),
      vendor('deepgram', 'benchmark-only', ['stt.batch']), // not active → excluded
      vendor('openai', 'active', ['llm.chat']), // lacks stt.batch → excluded
    ];
    const eligible = eligiblePrimaryVendors(vendors, 'stt.batch').map((v) => v.id);
    expect(eligible).toEqual(['speechmatics', 'assemblyai']);
  });

  it('swaps a primary without bumping version, and stamps version once at save', () => {
    const edited = applyPrimarySwap(policy, 'stt.batch', 'assemblyai');
    expect(edited.routes[0]?.primaryVendorId).toBe('assemblyai');
    expect(edited.version).toBe(3); // unchanged by the swap
    const forSave = preparePolicyForSave(edited, policy, 2_000);
    expect(forSave.version).toBe(4); // bumped once
    expect(forSave.updatedAt).toBe(2_000);
  });

  it('atomically promotes a fallback and preserves failover at the same position', () => {
    const withFallbacks: VendorRoutingPolicy = {
      ...policy,
      routes: [
        {
          ...batchRoute,
          fallbackVendorIds: ['assemblyai', 'soniox'],
        },
      ],
    };
    const edited = applyPrimarySwap(withFallbacks, 'stt.batch', 'assemblyai');
    expect(edited.routes[0]).toMatchObject({
      primaryVendorId: 'assemblyai',
      fallbackVendorIds: ['speechmatics', 'soniox'],
    });
  });

  it('stable-deduplicates a malformed legacy chain while promoting it', () => {
    const malformed: VendorRoutingPolicy = {
      ...policy,
      routes: [
        {
          ...batchRoute,
          fallbackVendorIds: ['speechmatics', 'speechmatics', 'soniox'],
        },
      ],
    };
    const edited = applyPrimarySwap(malformed, 'stt.batch', 'soniox');
    expect(edited.routes[0]).toMatchObject({
      primaryVendorId: 'soniox',
      fallbackVendorIds: ['speechmatics'],
    });
  });

  it('reports primary collisions, duplicate fallbacks, and duplicate capabilities', () => {
    const malformed: VendorRoutingPolicy = {
      ...policy,
      routes: [
        {
          ...batchRoute,
          fallbackVendorIds: ['speechmatics', 'assemblyai', 'assemblyai'],
        },
        { ...batchRoute, fallbackVendorIds: [] },
      ],
    };
    expect(routingChainProblems(malformed)).toEqual([
      "stt.batch fallback: primary vendor 'speechmatics' cannot also be a fallback",
      "stt.batch fallback: vendor 'assemblyai' is duplicated",
      'stt.batch: capability route is duplicated',
    ]);
  });

  it('reports duplicate selector keys after case normalization without merging selector kinds', () => {
    const malformed: VendorRoutingPolicy = {
      ...policy,
      routes: [
        {
          ...batchRoute,
          selectors: [
            { kind: 'language', match: 'bn', vendorId: 'speechmatics' },
            { kind: 'language', match: 'BN', vendorId: 'assemblyai' },
            { kind: 'region', match: 'BN', vendorId: 'assemblyai' },
          ],
        },
      ],
    };

    expect(routingChainProblems(malformed)).toEqual([
      'stt.batch selector language=BN: selector is duplicated',
    ]);
  });

  it('leaves the policy unchanged for an unknown capability', () => {
    const edited = applyPrimarySwap(policy, 'translation', 'x');
    expect(edited.routes[0]?.primaryVendorId).toBe('speechmatics');
  });

  it('diffs pending primary swaps', () => {
    const edited = applyPrimarySwap(policy, 'stt.batch', 'assemblyai');
    expect(pendingPrimarySwaps(policy, edited)).toEqual([
      { capability: 'stt.batch', from: 'speechmatics', to: 'assemblyai' },
    ]);
    expect(pendingPrimarySwaps(policy, policy)).toEqual([]);
  });

  it('detects every operational change while ignoring server-owned metadata', () => {
    const metadataOnly = { ...policy, version: 99, updatedAt: 9_999, updatedBy: 'server' };
    expect(hasOperationalRoutingChanges(policy, metadataOnly)).toBe(false);
    expect(operationalRoutingFingerprint(policy)).toBe(operationalRoutingFingerprint(metadataOnly));

    const thresholdChanged = structuredClone(policy);
    const route = thresholdChanged.routes[0];
    if (!route) throw new Error('test policy must contain stt.batch');
    route.failoverAfterConsecutiveErrors = 7;
    expect(hasOperationalRoutingChanges(policy, thresholdChanged)).toBe(true);
    expect(operationalRoutingFingerprint(policy)).not.toBe(
      operationalRoutingFingerprint(thresholdChanged)
    );
  });

  it('reapplies only pending primary intent onto a fresh base', () => {
    const original: VendorRoutingPolicy = {
      ...policy,
      routes: [
        {
          ...batchRoute,
          fallbackVendorIds: ['assemblyai', 'soniox'],
          failoverAfterConsecutiveErrors: 3,
        },
      ],
    };
    const edited = applyPrimarySwap(original, 'stt.batch', 'assemblyai');
    const originalRoute = original.routes[0];
    if (!originalRoute) throw new Error('original policy must contain stt.batch');
    const fresh: VendorRoutingPolicy = {
      ...original,
      version: 4,
      updatedAt: 4_000,
      routes: [
        {
          ...originalRoute,
          fallbackVendorIds: ['soniox', 'assemblyai'],
          failoverAfterConsecutiveErrors: 7,
        },
      ],
    };
    const freshRoute = fresh.routes[0];
    if (!freshRoute) throw new Error('fresh policy must contain stt.batch');

    const reapplied = reapplyPrimarySwapIntents(fresh, pendingPrimarySwaps(original, edited));

    expect(reapplied).toEqual({
      ...fresh,
      routes: [
        {
          ...freshRoute,
          primaryVendorId: 'assemblyai',
          fallbackVendorIds: ['soniox', 'speechmatics'],
        },
      ],
    });
    expect(reapplied.version).toBe(4);
    expect(reapplied.updatedAt).toBe(4_000);
    expect(reapplied.routes[0]?.failoverAfterConsecutiveErrors).toBe(7);
  });

  it('does not recreate a route removed from the fresh base while reapplying intent', () => {
    const edited = applyPrimarySwap(policy, 'stt.batch', 'assemblyai');
    const fresh = { ...policy, version: 4, routes: [] };

    expect(reapplyPrimarySwapIntents(fresh, pendingPrimarySwaps(policy, edited))).toEqual(fresh);
  });

  it('formats every operational routing-policy change in human-readable order', () => {
    const beforeRoute = {
      ...batchRoute,
      fallbackVendorIds: ['assemblyai'],
      selectors: [{ kind: 'language' as const, match: 'bn', vendorId: 'speechmatics' }],
    };
    const afterRoute = {
      ...beforeRoute,
      primaryVendorId: 'assemblyai',
      fallbackVendorIds: ['speechmatics', 'soniox'],
      selectors: [{ kind: 'region' as const, match: 'eu', vendorId: 'soniox' }],
      canary: { vendorId: 'soniox', percent: 25 },
      enabled: false,
      failoverAfterConsecutiveErrors: 5,
    };
    const changes: RoutingPolicyChange[] = [
      { kind: 'route', capability: 'stt.batch', before: null, after: afterRoute },
      { kind: 'route', capability: 'stt.batch', before: beforeRoute, after: null },
      { kind: 'route', capability: 'stt.batch', before: beforeRoute, after: afterRoute },
      {
        kind: 'primary',
        capability: 'stt.batch',
        before: 'speechmatics',
        after: 'assemblyai',
      },
      {
        kind: 'fallbacks',
        capability: 'stt.batch',
        before: [],
        after: ['speechmatics', 'soniox'],
      },
      {
        kind: 'selectors',
        capability: 'stt.batch',
        before: [],
        after: afterRoute.selectors,
      },
      {
        kind: 'canary',
        capability: 'stt.batch',
        before: null,
        after: { vendorId: 'soniox', percent: 25 },
      },
      { kind: 'enabled', capability: 'stt.batch', before: true, after: false },
      { kind: 'failoverThreshold', capability: 'stt.batch', before: 1, after: 5 },
    ];

    expect(changes.map(routingPolicyChangeSummaryLine)).toEqual([
      'stt.batch route added: primary assemblyai; fallbacks speechmatics → soniox; selectors region=eu → soniox; canary 25% → soniox; disabled; fail over after 5 consecutive errors',
      'stt.batch route removed: primary speechmatics; fallbacks assemblyai; selectors language=bn → speechmatics; no canary; enabled; fail over after 3 consecutive errors',
      'stt.batch route replaced: [primary speechmatics; fallbacks assemblyai; selectors language=bn → speechmatics; no canary; enabled; fail over after 3 consecutive errors] → [primary assemblyai; fallbacks speechmatics → soniox; selectors region=eu → soniox; canary 25% → soniox; disabled; fail over after 5 consecutive errors]',
      'stt.batch primary: speechmatics → assemblyai',
      'stt.batch fallbacks: none → speechmatics → soniox',
      'stt.batch selectors: none → region=eu → soniox',
      'stt.batch canary: none → 25% → soniox',
      'stt.batch: enabled → disabled',
      'stt.batch failover threshold: 1 consecutive error → 5 consecutive errors',
    ]);
  });

  it('summarises preview side effects, and flags a clean change', () => {
    const dirty: VendorChangeSideEffectPreview = {
      capability: 'stt.batch',
      fromVendorId: 'speechmatics',
      toVendorId: 'assemblyai',
      rateCardsResolved: false,
      missingRateCardSkus: ['batch_standard', 'batch_enhanced'],
      marginDeltaP50: 0,
      marginDeltaP95: 0,
      plansBelowTarget: ['pro'],
      requiresPricingVerification: true,
    };
    expect(previewSummaryLine(dirty)).toContain('2 unpriced SKU(s)');
    expect(previewSummaryLine(dirty)).toContain('pricing verification required');
    expect(previewSummaryLine(dirty)).toContain('1 plan(s) below margin target');

    const clean: VendorChangeSideEffectPreview = {
      ...dirty,
      rateCardsResolved: true,
      missingRateCardSkus: [],
      plansBelowTarget: [],
      requiresPricingVerification: false,
    };
    expect(previewSummaryLine(clean)).toBe('stt.batch → assemblyai · no blocking side effects');
  });
});
