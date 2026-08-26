import { VendorRoutingPolicy as VendorRoutingPolicySchema } from '@lumen/shared-contracts';
import type { VendorRoutingPolicy } from '@lumen/shared-contracts';
import { describe, expect, it } from 'vitest';
import { FakeBatchTranscriber, ProviderRegistry } from './index.js';
import {
  canaryBucket,
  defaultRoutingPolicy,
  diffRoutingPolicies,
  diffVendorRoutingMoves,
  resolveAdapter,
  resolveVendorChain,
  resolveVendorForCapability,
  routeFor,
  summarizeRouting,
} from './routing.js';
import { defaultVendorSeed } from './vendor-seed.js';

function policy(
  overrides: Partial<VendorRoutingPolicy['routes'][number]> = {}
): VendorRoutingPolicy {
  return {
    version: 1,
    updatedAt: 1_700_000_000_000,
    routes: [
      {
        capability: 'stt.batch',
        primaryVendorId: 'assemblyai',
        fallbackVendorIds: ['deepgram', 'speechmatics'],
        selectors: [{ kind: 'language', match: 'bn', vendorId: 'speechmatics' }],
        failoverAfterConsecutiveErrors: 3,
        enabled: true,
        ...overrides,
      },
    ],
  };
}

describe('resolveVendorChain', () => {
  it('puts a matching selector first, then primary, then fallbacks (deduped)', () => {
    const chain = resolveVendorChain(policy(), 'stt.batch', { language: 'bn' });
    // speechmatics matches the bn selector → first; it also appears in fallbacks → deduped.
    expect(chain).toEqual(['speechmatics', 'assemblyai', 'deepgram']);
  });

  it('without a matching selector, primary leads', () => {
    const chain = resolveVendorChain(policy(), 'stt.batch', { language: 'en' });
    expect(chain).toEqual(['assemblyai', 'deepgram', 'speechmatics']);
  });

  it('language selector matches by base tag (bn ↔ bn-BD)', () => {
    const chain = resolveVendorChain(policy(), 'stt.batch', { language: 'bn-BD' });
    expect(chain[0]).toBe('speechmatics');
  });

  it('returns [] for an unrouted or disabled capability', () => {
    expect(resolveVendorChain(policy(), 'llm.chat')).toEqual([]);
    expect(resolveVendorChain(policy({ enabled: false }), 'stt.batch')).toEqual([]);
  });

  it('language selector beats plan selector regardless of declared order (LUM-0061 precedence)', () => {
    // plan selector declared FIRST, language selector SECOND — language must still win.
    const p = policy({
      primaryVendorId: 'assemblyai',
      fallbackVendorIds: [],
      selectors: [
        { kind: 'planSlug', match: 'pro', vendorId: 'gladia' },
        { kind: 'language', match: 'bn', vendorId: 'soniox' },
      ],
    });
    const chain = resolveVendorChain(p, 'stt.batch', { language: 'bn', planSlug: 'pro' });
    // language (soniox) resolves ahead of plan (gladia) despite being declared later.
    expect(chain[0]).toBe('soniox');
    expect(chain.indexOf('soniox')).toBeLessThan(chain.indexOf('gladia'));
  });
});

describe('canaryBucket', () => {
  it('is deterministic and in [0,100)', () => {
    expect(canaryBucket('user-1')).toBe(canaryBucket('user-1'));
    for (const k of ['', 'a', 'user-42', 'x'.repeat(50)]) {
      const b = canaryBucket(k);
      expect(b).toBeGreaterThanOrEqual(0);
      expect(b).toBeLessThan(100);
    }
    // Distinct keys don't all collapse to one bucket.
    const buckets = new Set(Array.from({ length: 20 }, (_, i) => canaryBucket(`u${i}`)));
    expect(buckets.size).toBeGreaterThan(1);
  });
});

describe('resolveVendorChain — canary rollout', () => {
  it('sends 100% to the canary (ahead of primary) and 0% to none', () => {
    const full = policy({ canary: { vendorId: 'soniox', percent: 100 } });
    expect(resolveVendorChain(full, 'stt.batch', { bucketKey: 'anyone' })[0]).toBe('soniox');
    const none = policy({ canary: { vendorId: 'soniox', percent: 0 } });
    expect(resolveVendorChain(none, 'stt.batch', { bucketKey: 'anyone' })).not.toContain('soniox');
  });

  it('is deterministic per bucket key: canary iff bucket < percent', () => {
    const p = policy({ canary: { vendorId: 'soniox', percent: 50 } });
    for (const key of ['user-1', 'user-2', 'user-99', 'zzz']) {
      const chain = resolveVendorChain(p, 'stt.batch', { bucketKey: key });
      expect(chain).toEqual(resolveVendorChain(p, 'stt.batch', { bucketKey: key })); // stable
      expect(chain.includes('soniox')).toBe(canaryBucket(key) < 50);
    }
  });

  it('lets an explicit selector still win over the canary', () => {
    const p = policy({
      selectors: [{ kind: 'language', match: 'bn', vendorId: 'speechmatics' }],
      canary: { vendorId: 'soniox', percent: 100 },
    });
    const chain = resolveVendorChain(p, 'stt.batch', { language: 'bn', bucketKey: 'anyone' });
    expect(chain[0]).toBe('speechmatics'); // selector leads
    expect(chain.indexOf('soniox')).toBeGreaterThan(0); // canary sits behind the selector
  });
});

describe('defaultRoutingPolicy', () => {
  it('is schema-valid and encodes the Bengali wedge', () => {
    const p = defaultRoutingPolicy(1_700_000_000_000);
    expect(() => VendorRoutingPolicySchema.parse(p)).not.toThrow();
    // Bengali batch STT routes to Speechmatics via the language selector.
    expect(resolveVendorChain(p, 'stt.batch', { language: 'bn' })[0]).toBe('speechmatics');
    // Recap/chat go to AssemblyAI.
    expect(resolveVendorChain(p, 'llm.recap')).toEqual(['assemblyai']);
  });
});

describe('resolveVendorForCapability', () => {
  it('returns the routed chain head for a capability, honoring context selectors', () => {
    const vendorFor = resolveVendorForCapability(policy(), { language: 'bn' });
    // bn selector → speechmatics leads the batch chain.
    expect(vendorFor('stt.batch')).toBe('speechmatics');
  });

  it('without a matching selector, returns the primary vendor', () => {
    const vendorFor = resolveVendorForCapability(policy(), { language: 'en' });
    expect(vendorFor('stt.batch')).toBe('assemblyai');
  });

  it('falls back for an unrouted capability (default speechmatics)', () => {
    const vendorFor = resolveVendorForCapability(policy());
    expect(vendorFor('llm.chat')).toBe('speechmatics');
  });

  it('honors a custom fallback for unrouted capabilities', () => {
    const vendorFor = resolveVendorForCapability(policy(), {}, 'deepgram');
    expect(vendorFor('llm.chat')).toBe('deepgram');
  });
});

describe('routeFor', () => {
  it('returns the route when enabled, null when disabled', () => {
    expect(routeFor(policy(), 'stt.batch')?.primaryVendorId).toBe('assemblyai');
    expect(routeFor(policy({ enabled: false }), 'stt.batch')).toBeNull();
  });
});

describe('resolveAdapter', () => {
  it('picks the first ROUTED vendor that also has a registered adapter', () => {
    const registry = new ProviderRegistry();
    // Only speechmatics is registered; the bn selector routes to it first anyway.
    registry.register({
      vendorId: 'speechmatics',
      capability: 'stt.batch',
      factory: () => new FakeBatchTranscriber('speechmatics'),
    });
    const { vendorId, adapter } = resolveAdapter(registry, policy(), 'stt.batch', {
      language: 'bn',
    });
    expect(vendorId).toBe('speechmatics');
    expect(adapter).toBeTruthy();
  });

  it('skips routed vendors with no adapter and falls through to a registered one', () => {
    const registry = new ProviderRegistry();
    // English context → chain is [assemblyai, deepgram, speechmatics]; only the last is registered.
    registry.register({
      vendorId: 'speechmatics',
      capability: 'stt.batch',
      factory: () => new FakeBatchTranscriber('speechmatics'),
    });
    const { vendorId } = resolveAdapter(registry, policy(), 'stt.batch', { language: 'en' });
    expect(vendorId).toBe('speechmatics');
  });

  it('throws when no routed vendor has an adapter', () => {
    const registry = new ProviderRegistry();
    expect(() => resolveAdapter(registry, policy(), 'stt.batch', { language: 'en' })).toThrow(
      /No registered adapter/
    );
  });

  it('throws when the capability is unrouted', () => {
    const registry = new ProviderRegistry();
    expect(() => resolveAdapter(registry, policy(), 'llm.chat')).toThrow(/No enabled route/);
  });
});

describe('diffVendorRoutingMoves', () => {
  it('emits a change when a primary vendor differs; added route has from=null', () => {
    const oldP = defaultRoutingPolicy(1);
    // Swap stt.batch primary to deepgram.
    const newP = {
      ...oldP,
      routes: oldP.routes.map((r) =>
        r.capability === 'stt.batch' ? { ...r, primaryVendorId: 'deepgram' as const } : r
      ),
    };
    expect(diffVendorRoutingMoves(oldP, newP)).toEqual([
      { capability: 'stt.batch', fromVendorId: 'speechmatics', toVendorId: 'deepgram' },
    ]);
    // From a null baseline, every route is an addition.
    expect(diffVendorRoutingMoves(null, oldP).length).toBe(oldP.routes.length);
  });

  it('emits nothing when primaries are unchanged', () => {
    const p = defaultRoutingPolicy(1);
    expect(diffVendorRoutingMoves(p, p)).toEqual([]);
  });

  it('detects a re-pointed language selector the primary-only diff missed', () => {
    const oldP = defaultRoutingPolicy(1); // stt.batch bn selector → speechmatics
    // Re-point ONLY the bn selector to soniox; primary stays speechmatics.
    const newP = {
      ...oldP,
      routes: oldP.routes.map((r) =>
        r.capability === 'stt.batch'
          ? {
              ...r,
              selectors: [{ kind: 'language' as const, match: 'bn', vendorId: 'soniox' as const }],
            }
          : r
      ),
    };
    expect(diffVendorRoutingMoves(oldP, newP)).toEqual([
      {
        capability: 'stt.batch',
        fromVendorId: 'speechmatics',
        toVendorId: 'soniox',
        selector: { kind: 'language', match: 'bn' },
      },
    ]);
  });

  it('treats an added selector as a change from the old primary', () => {
    const oldP = defaultRoutingPolicy(1);
    const newP = {
      ...oldP,
      routes: oldP.routes.map((r) =>
        r.capability === 'llm.recap' // no selectors by default; primary assemblyai
          ? {
              ...r,
              selectors: [{ kind: 'language' as const, match: 'es', vendorId: 'soniox' as const }],
            }
          : r
      ),
    };
    expect(diffVendorRoutingMoves(oldP, newP)).toEqual([
      {
        capability: 'llm.recap',
        fromVendorId: 'assemblyai',
        toVendorId: 'soniox',
        selector: { kind: 'language', match: 'es' },
      },
    ]);
  });

  it('a removed selector reverts its match to the new primary', () => {
    const oldP = defaultRoutingPolicy(1); // stt.batch bn → speechmatics selector
    const newP = {
      ...oldP,
      routes: oldP.routes.map((r) =>
        r.capability === 'stt.batch'
          ? { ...r, primaryVendorId: 'deepgram' as const, selectors: [] }
          : r
      ),
    };
    // Primary change AND bn (was insulated at speechmatics) now falls to deepgram.
    expect(diffVendorRoutingMoves(oldP, newP)).toEqual([
      { capability: 'stt.batch', fromVendorId: 'speechmatics', toVendorId: 'deepgram' },
      {
        capability: 'stt.batch',
        fromVendorId: 'speechmatics',
        toVendorId: 'deepgram',
        selector: { kind: 'language', match: 'bn' },
      },
    ]);
  });

  it('a selector insulates its match from a primary-only change', () => {
    const oldP = defaultRoutingPolicy(1); // stt.batch bn selector → speechmatics
    // Change only the primary; the bn selector stays speechmatics.
    const newP = {
      ...oldP,
      routes: oldP.routes.map((r) =>
        r.capability === 'stt.batch' ? { ...r, primaryVendorId: 'deepgram' as const } : r
      ),
    };
    // Only the primary (non-bn traffic) moves; bn stays on speechmatics → no selector change.
    expect(diffVendorRoutingMoves(oldP, newP)).toEqual([
      { capability: 'stt.batch', fromVendorId: 'speechmatics', toVendorId: 'deepgram' },
    ]);
  });
});

describe('diffRoutingPolicies', () => {
  it('reports every operational field change in deterministic order', () => {
    const oldPolicy = policy();
    const oldRoute = oldPolicy.routes[0];
    if (!oldRoute) throw new Error('test policy must contain stt.batch');
    const newPolicy: VendorRoutingPolicy = {
      ...oldPolicy,
      routes: [
        {
          ...oldRoute,
          primaryVendorId: 'speechmatics',
          fallbackVendorIds: ['soniox', 'deepgram'],
          selectors: [
            { kind: 'region', match: 'eu', vendorId: 'speechmatics' },
            { kind: 'language', match: 'bn', vendorId: 'soniox' },
          ],
          canary: { vendorId: 'soniox', percent: 25 },
          enabled: false,
          failoverAfterConsecutiveErrors: 5,
        },
      ],
    };

    expect(diffRoutingPolicies(oldPolicy, newPolicy).map((change) => change.kind)).toEqual([
      'primary',
      'fallbacks',
      'selectors',
      'canary',
      'enabled',
      'failoverThreshold',
    ]);
  });

  it('treats fallback and selector order as operational', () => {
    const oldPolicy = policy();
    const oldRoute = oldPolicy.routes[0];
    if (!oldRoute) throw new Error('test policy must contain stt.batch');
    const reordered: VendorRoutingPolicy = {
      ...oldPolicy,
      routes: [
        {
          ...oldRoute,
          fallbackVendorIds: [...oldRoute.fallbackVendorIds].reverse(),
          selectors: [{ kind: 'region', match: 'eu', vendorId: 'deepgram' }, ...oldRoute.selectors],
        },
      ],
    };
    const reorderedRoute = reordered.routes[0];
    if (!reorderedRoute) throw new Error('test policy must contain stt.batch');
    const reorderedAgain: VendorRoutingPolicy = {
      ...reordered,
      routes: [
        {
          ...reorderedRoute,
          selectors: [...reorderedRoute.selectors].reverse(),
        },
      ],
    };

    expect(diffRoutingPolicies(oldPolicy, reordered).map((change) => change.kind)).toEqual([
      'fallbacks',
      'selectors',
    ]);
    expect(diffRoutingPolicies(reordered, reorderedAgain).map((change) => change.kind)).toEqual([
      'selectors',
    ]);
  });

  it('emits one route record for additions and removals', () => {
    const oldPolicy = defaultRoutingPolicy(1);
    const removed = oldPolicy.routes[0];
    if (!removed) throw new Error('default policy must contain a route');
    const replacement = policy().routes[0];
    if (!replacement) throw new Error('test policy must contain a route');
    const newPolicy: VendorRoutingPolicy = {
      ...oldPolicy,
      routes: [...oldPolicy.routes.slice(1), { ...replacement, capability: 'speaker.identity' }],
    };

    expect(diffRoutingPolicies(oldPolicy, newPolicy)).toEqual([
      { kind: 'route', capability: removed.capability, before: removed, after: null },
      {
        kind: 'route',
        capability: 'speaker.identity',
        before: null,
        after: { ...replacement, capability: 'speaker.identity' },
      },
    ]);
  });
});

describe('summarizeRouting', () => {
  it('marks the primary active state and the Bengali selector', () => {
    const rows = summarizeRouting(defaultRoutingPolicy(1), defaultVendorSeed(1));
    const batch = rows.find((r) => r.capability === 'stt.batch');
    expect(batch?.primaryVendorId).toBe('speechmatics');
    expect(batch?.primaryActive).toBe(true); // speechmatics is active in the seed
    expect(batch?.hasBengaliSelector).toBe(true);
    const recap = rows.find((r) => r.capability === 'llm.recap');
    expect(recap?.hasBengaliSelector).toBe(false);
    // No canary by default; surfaces one when set.
    expect(batch?.canary).toBeNull();
  });

  it('surfaces an active canary rollout for the dashboard', () => {
    const base = defaultRoutingPolicy(1);
    const withCanary = {
      ...base,
      routes: base.routes.map((r) =>
        r.capability === 'stt.batch'
          ? { ...r, canary: { vendorId: 'soniox' as const, percent: 25 } }
          : r
      ),
    };
    const batch = summarizeRouting(withCanary, defaultVendorSeed(1)).find(
      (r) => r.capability === 'stt.batch'
    );
    expect(batch?.canary).toEqual({ vendorId: 'soniox', percent: 25 });
  });
});
