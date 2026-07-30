import type {
  Vendor,
  VendorChangeSideEffectPreview,
  VendorRoutingPolicy,
} from '@lumen/shared-contracts';
import { describe, expect, it } from 'vitest';
import {
  applyPrimarySwap,
  eligiblePrimaryVendors,
  pendingPrimarySwaps,
  preparePolicyForSave,
  previewSummaryLine,
  routingChainProblems,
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
