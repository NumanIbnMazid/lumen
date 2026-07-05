import { VendorRoutingPolicy as VendorRoutingPolicySchema } from '@lumen/shared-contracts';
import type { VendorRoutingPolicy } from '@lumen/shared-contracts';
import { describe, expect, it } from 'vitest';
import { FakeBatchTranscriber, ProviderRegistry } from './index.js';
import { defaultRoutingPolicy, resolveAdapter, resolveVendorChain, routeFor } from './routing.js';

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
