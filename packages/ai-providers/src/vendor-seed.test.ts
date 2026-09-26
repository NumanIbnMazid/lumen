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

  it('deployed providers are active while unimplemented candidates stay benchmark-only', () => {
    expect(byId.get('speechmatics')?.status).toBe('active');
    expect(byId.get('assemblyai')?.status).toBe('active');
    expect(byId.get('meta')?.status).toBe('active');
    expect(byId.get('deepgram')?.status).toBe('benchmark-only');
  });

  it('live STT vendors declare the authMode their provisioning strategy expects', () => {
    // temp-token → direct client connect (a client-safe short-lived token exists).
    expect(byId.get('speechmatics')?.authMode).toBe('temp-token');
    expect(byId.get('elevenlabs')?.authMode).toBe('temp-token');
    // Soniox also provides scoped temporary keys, so live audio can use the
    // vendor's documented lowest-latency direct-stream path.
    expect(byId.get('soniox')?.authMode).toBe('temp-token');
    expect(byId.get('assemblyai')?.authMode).toBe('server-proxy');
    expect(byId.get('meta')?.authMode).toBe('server-proxy');
  });

  it('distinguishes documented Bengali support from unsupported or unverified vendors', () => {
    expect(byId.get('speechmatics')?.supportsBengali).toBe(true);
    expect(byId.get('meta')?.supportsBengali).toBe(true);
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
    // Muse has a deployed live adapter, but no advertised batch capability.
    const bad: VendorRoutingPolicy = {
      version: 1,
      updatedAt: 1,
      routes: [
        {
          capability: 'stt.batch',
          primaryVendorId: 'meta',
          fallbackVendorIds: [],
          selectors: [],
          failoverAfterConsecutiveErrors: 3,
          enabled: true,
        },
      ],
    };
    const problems = validateRoutingPolicy(bad, seed);
    expect(problems.some((p) => /does not advertise 'stt.batch'/.test(p))).toBe(true);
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
    ['phantom-live', 'stt.live', "unknown vendor 'phantom-live'"],
    ['deepgram', 'stt.live', "vendor 'deepgram' is benchmark-only, not active"],
    ['meta', 'stt.batch', "vendor 'meta' does not advertise 'stt.batch'"],
  ])('rejects an unsafe %s canary for %s', (vendorId, capability, expectedProblem) => {
    const bad = defaultRoutingPolicy(1);
    const route = bad.routes.find((candidate) => candidate.capability === capability);
    if (!route) throw new Error('default policy must contain the tested capability');
    route.canary = { vendorId, percent: 100 };
    expect(validateRoutingPolicy(bad, seed)).toEqual(
      expect.arrayContaining([expect.stringContaining(expectedProblem)])
    );
  });

  it.each(['assemblyai', 'meta'])(
    'accepts %s live speech and diarization capability routes',
    (vendorId) => {
      const candidate = defaultRoutingPolicy(1);
      const live = candidate.routes.find((route) => route.capability === 'stt.live');
      if (!live) throw new Error('default policy must contain stt.live');
      live.primaryVendorId = vendorId;
      live.fallbackVendorIds = [];
      candidate.routes.push({ ...live, capability: 'diarization' });
      expect(validateRoutingPolicy(candidate, seed)).toEqual([]);
      expect(vendorsForCapability(seed, 'stt.live').map((vendor) => vendor.id)).toContain(vendorId);
      expect(vendorsForCapability(seed, 'diarization').map((vendor) => vendor.id)).toContain(
        vendorId
      );
    }
  );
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
