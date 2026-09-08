import { defaultRoutingPolicy } from '@lumen/ai-providers';
import { describe, expect, it } from 'vitest';
import { InMemoryStore } from '../db/memory.js';
import { readRoutingPolicyState, validateOperationalRoutingPolicy } from './routing-policy.js';

describe('readRoutingPolicyState', () => {
  it('uses the server-owned empty-store revision instead of configured metadata', async () => {
    const configured = {
      ...defaultRoutingPolicy(1_800_000_000_000),
      version: 37,
    };

    await expect(
      readRoutingPolicyState(new InMemoryStore(), configured, 1_800_000_000_001)
    ).resolves.toMatchObject({
      state: 'valid',
      revision: 0,
      policy: { version: 0 },
      source: 'configured',
    });
  });

  it('rejects first-choice vendors that have no deployed adapter', () => {
    const candidate = defaultRoutingPolicy(1_800_000_000_000);
    const batch = candidate.routes.find((route) => route.capability === 'stt.batch');
    if (!batch) throw new Error('default policy must contain stt.batch');
    batch.primaryVendorId = 'assemblyai';
    batch.fallbackVendorIds = ['speechmatics'];

    expect(validateOperationalRoutingPolicy(candidate)).toContain(
      "stt.batch primary: vendor 'assemblyai' has no deployed stt.batch adapter"
    );
  });

  it('accepts the default policy without advertising an unsupported fallback', () => {
    const candidate = defaultRoutingPolicy(1_800_000_000_000);
    expect(validateOperationalRoutingPolicy(candidate)).toEqual([]);
    expect(
      candidate.routes.find((route) => route.capability === 'stt.batch')?.fallbackVendorIds
    ).toEqual([]);
  });

  it.each(['assemblyai', 'meta'])(
    'accepts the deployed %s live adapter in each routing position',
    async (vendorId) => {
      for (const position of ['primary', 'fallback', 'selector', 'canary']) {
        const candidate = defaultRoutingPolicy(1_800_000_000_000);
        const live = candidate.routes.find((route) => route.capability === 'stt.live');
        if (!live) throw new Error('default policy must contain stt.live');
        if (position === 'primary') live.primaryVendorId = vendorId;
        if (position === 'fallback') live.fallbackVendorIds = [vendorId];
        if (position === 'selector') live.selectors = [{ kind: 'language', match: 'en', vendorId }];
        if (position === 'canary') live.canary = { vendorId, percent: 50 };
        expect(validateOperationalRoutingPolicy(candidate)).toEqual([]);
        expect(
          await readRoutingPolicyState(new InMemoryStore(), candidate, 1_800_000_000_001)
        ).toMatchObject({ state: 'valid', source: 'configured' });
      }
    }
  );

  it('rejects unsupported fallbacks and selector kinds execution cannot evaluate', () => {
    const candidate = defaultRoutingPolicy(1_800_000_000_000);
    const batch = candidate.routes.find((route) => route.capability === 'stt.batch');
    const recap = candidate.routes.find((route) => route.capability === 'llm.recap');
    if (!batch || !recap) throw new Error('default routes missing');
    batch.fallbackVendorIds = ['assemblyai'];
    recap.selectors = [
      { kind: 'experiment', match: 'unavailable-context', vendorId: 'assemblyai' },
    ];

    expect(validateOperationalRoutingPolicy(candidate)).toEqual([
      "stt.batch fallback 1: vendor 'assemblyai' has no deployed stt.batch adapter",
      "llm.recap experiment selector 'unavailable-context': this execution path cannot evaluate that selector kind",
    ]);
  });
});
