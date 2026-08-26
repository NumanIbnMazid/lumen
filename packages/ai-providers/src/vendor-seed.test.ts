import { Vendor as VendorSchema } from '@lumen/shared-contracts';
import type { VendorRoutingPolicy } from '@lumen/shared-contracts';
import { describe, expect, it } from 'vitest';
import { defaultRoutingPolicy } from './routing.js';
import {
  defaultVendorSeed,
  languageCoverage,
  validateRoutingPolicy,
  vendorsForCapability,
} from './vendor-seed.js';

describe('defaultVendorSeed', () => {
  const seed = defaultVendorSeed(1_700_000_000_000);

  it('every record is schema-valid', () => {
    for (const v of seed) expect(() => VendorSchema.parse(v)).not.toThrow();
  });

  const byId = new Map(seed.map((v) => [v.id, v]));

  it('the two adapter-backed vendors are active; the rest are benchmark-only', () => {
    expect(byId.get('speechmatics')?.status).toBe('active');
    expect(byId.get('assemblyai')?.status).toBe('active');
    expect(byId.get('deepgram')?.status).toBe('benchmark-only');
  });

  it('live STT vendors declare the authMode their provisioning strategy expects', () => {
    // temp-token → direct client connect (a client-safe short-lived token exists).
    expect(byId.get('speechmatics')?.authMode).toBe('temp-token');
    expect(byId.get('elevenlabs')?.authMode).toBe('temp-token');
    // Soniox also provides scoped temporary keys, so live audio can use the
    // vendor's documented lowest-latency direct-stream path.
    expect(byId.get('soniox')?.authMode).toBe('temp-token');
  });

  it('encodes the Bengali wedge only where verified (Speechmatics)', () => {
    expect(byId.get('speechmatics')?.supportsBengali).toBe(true);
    // Unverified vendors do NOT claim Bengali.
    expect(byId.get('deepgram')?.supportsBengali).toBe(false);
    expect(byId.get('assemblyai')?.supportsBengali).toBe(false);
  });
});

describe('validateRoutingPolicy', () => {
  const seed = defaultVendorSeed(1_700_000_000_000);

  it('the default routing policy is valid against the seed', () => {
    // NOTE: default policy routes stt.live/stt.batch → speechmatics, llm.* → assemblyai;
    // both are active and advertise those capabilities.
    expect(validateRoutingPolicy(defaultRoutingPolicy(1), seed)).toEqual([]);
  });

  it('flags a route to an unknown vendor', () => {
    const bad: VendorRoutingPolicy = {
      version: 1,
      updatedAt: 1,
      routes: [
        {
          capability: 'stt.batch',
          primaryVendorId: 'nonexistent',
          fallbackVendorIds: [],
          selectors: [],
          failoverAfterConsecutiveErrors: 3,
          enabled: true,
        },
      ],
    };
    const problems = validateRoutingPolicy(bad, seed);
    expect(problems.some((p) => /unknown vendor 'nonexistent'/.test(p))).toBe(true);
  });

  it("flags a vendor that doesn't advertise the routed capability", () => {
    // assemblyai has no stt.live capability in the seed.
    const bad: VendorRoutingPolicy = {
      version: 1,
      updatedAt: 1,
      routes: [
        {
          capability: 'stt.live',
          primaryVendorId: 'assemblyai',
          fallbackVendorIds: [],
          selectors: [],
          failoverAfterConsecutiveErrors: 3,
          enabled: true,
        },
      ],
    };
    const problems = validateRoutingPolicy(bad, seed);
    expect(problems.some((p) => /does not advertise 'stt.live'/.test(p))).toBe(true);
  });

  it('flags routing to a non-active (benchmark-only) vendor', () => {
    const bad: VendorRoutingPolicy = {
      version: 1,
      updatedAt: 1,
      routes: [
        {
          capability: 'stt.batch',
          primaryVendorId: 'deepgram',
          fallbackVendorIds: [],
          selectors: [],
          failoverAfterConsecutiveErrors: 3,
          enabled: true,
        },
      ],
    };
    const problems = validateRoutingPolicy(bad, seed);
    expect(problems.some((p) => /is benchmark-only, not active/.test(p))).toBe(true);
  });

  it('rejects a primary repeated as a fallback and duplicate fallback ids', () => {
    const bad = defaultRoutingPolicy(1);
    const route = bad.routes[0];
    if (!route) throw new Error('default policy must contain stt.batch');
    route.fallbackVendorIds = ['speechmatics', 'assemblyai', 'assemblyai'];
    expect(validateRoutingPolicy(bad, seed)).toEqual(
      expect.arrayContaining([
        "stt.batch fallback: primary vendor 'speechmatics' cannot also be a fallback",
        "stt.batch fallback: vendor 'assemblyai' is duplicated",
      ])
    );
  });

  it('rejects duplicate capability routes even when one route is disabled', () => {
    const bad = defaultRoutingPolicy(1);
    const route = bad.routes[0];
    if (!route) throw new Error('default policy must contain stt.batch');
    bad.routes.push({ ...route, enabled: false });
    expect(validateRoutingPolicy(bad, seed)).toContain('stt.batch: capability route is duplicated');
  });

  it('rejects duplicate normalized selector keys', () => {
    const bad = defaultRoutingPolicy(1);
    const route = bad.routes[0];
    if (!route) throw new Error('default policy must contain stt.batch');
    route.selectors = [
      { kind: 'language', match: 'BN', vendorId: 'speechmatics' },
      { kind: 'language', match: 'bn', vendorId: 'soniox' },
    ];
    expect(validateRoutingPolicy(bad, seed)).toContain(
      'stt.batch selector language=bn: selector is duplicated'
    );
  });

  it.each([
    ['phantom-live', "unknown vendor 'phantom-live'"],
    ['deepgram', "vendor 'deepgram' is benchmark-only, not active"],
    ['assemblyai', "vendor 'assemblyai' does not advertise 'stt.live'"],
  ])('rejects an unsafe %s live canary', (vendorId, expectedProblem) => {
    const bad = defaultRoutingPolicy(1);
    const route = bad.routes.find((candidate) => candidate.capability === 'stt.live');
    if (!route) throw new Error('default policy must contain stt.live');
    route.canary = { vendorId, percent: 100 };
    expect(validateRoutingPolicy(bad, seed)).toEqual(
      expect.arrayContaining([expect.stringContaining(expectedProblem)])
    );
  });
});

describe('language coverage', () => {
  const seed = defaultVendorSeed(1_700_000_000_000);

  it('vendorsForCapability returns only active vendors advertising it', () => {
    const ids = vendorsForCapability(seed, 'llm.recap').map((v) => v.id);
    expect(ids).toContain('assemblyai');
    expect(ids).not.toContain('deepgram'); // benchmark-only
  });

  it('languageCoverage finds Bengali batch STT via Speechmatics (base-tag match)', () => {
    const cov = languageCoverage(seed, 'stt.batch', 'bn-BD');
    expect(cov.vendorIds).toContain('speechmatics');
    expect(cov.anyBengali).toBe(true);
  });

  it('reports no Bengali coverage for a capability without a Bengali-flagged vendor', () => {
    // llm.recap is assemblyai (supportsBengali=false).
    expect(languageCoverage(seed, 'llm.recap', 'bn').anyBengali).toBe(false);
  });
});
