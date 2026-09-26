import { SEED_RATE_CARDS } from '@lumen/billing-core';
import { makeRateLookup } from '@lumen/billing-core';
import type { UsageEvent } from '@lumen/shared-contracts';
import { describe, expect, it, vi } from 'vitest';
import { InMemoryStore } from '../db/memory.js';
import { enrichUsageEventsForIngest, recomputeUsageRowCostUsd } from './usage-enrich.js';

describe('recomputeUsageRowCostUsd', () => {
  const rates = makeRateLookup(SEED_RATE_CARDS);

  it('computes live STT cost when ledger stored zero', () => {
    const cost = recomputeUsageRowCostUsd(
      {
        kind: 'stt.stream.tick',
        billableSeconds: 3600,
        inTokens: 0,
        outTokens: 0,
        estCostUsd: 0,
        eventCount: 1,
      },
      rates,
      'enhanced'
    );
    expect(cost).toBeCloseTo(0.56, 2);
  });

  it('computes batch STT at standard rate', () => {
    const cost = recomputeUsageRowCostUsd(
      {
        kind: 'stt.batch.complete',
        billableSeconds: 3600,
        inTokens: 0,
        outTokens: 0,
        estCostUsd: 0,
        eventCount: 1,
      },
      rates,
      'standard'
    );
    expect(cost).toBeCloseTo(0.24, 2);
  });

  it('ignores legacy kind-as-channel aggregate fallback', () => {
    const cost = recomputeUsageRowCostUsd(
      {
        kind: 'stt.stream.tick',
        channel: 'stt.stream.tick',
        billableSeconds: 3600,
        inTokens: 0,
        outTokens: 0,
        estCostUsd: 0,
        eventCount: 28,
      },
      rates,
      'enhanced'
    );
    expect(cost).toBeCloseTo(0.56, 2);
  });
});

describe('enrichUsageEventsForIngest — vendor/capability attribution (LUM-0043)', () => {
  const baseEvent = (kind: UsageEvent['kind'], over: Partial<UsageEvent> = {}): UsageEvent => ({
    clientEventId: '00000000-0000-0000-0000-000000000001',
    userId: 'u1',
    kind,
    meetingId: 'm1',
    billableSeconds: 60,
    inTokens: 0,
    outTokens: 0,
    estCostUsd: 0,
    createdAt: 1_700_000_000_000,
    ...over,
  });

  it('stamps capability (from kind) + a default vendorId on STT and LLM events', async () => {
    const store = new InMemoryStore();
    const [live, batch, recap, chat] = await enrichUsageEventsForIngest(store, 'u1', [
      baseEvent('stt.stream.tick'),
      baseEvent('stt.batch.complete'),
      baseEvent('recap.complete', { billableSeconds: 0, inTokens: 100, outTokens: 50 }),
      baseEvent('chat.complete', { billableSeconds: 0, inTokens: 100, outTokens: 50 }),
    ]);

    expect(live?.metadata).toMatchObject({ capability: 'stt.live', vendorId: 'speechmatics' });
    expect(batch?.metadata).toMatchObject({ capability: 'stt.batch', vendorId: 'speechmatics' });
    expect(recap?.metadata).toMatchObject({ capability: 'llm.recap', vendorId: 'assemblyai' });
    expect(chat?.metadata).toMatchObject({ capability: 'llm.chat', vendorId: 'assemblyai' });
  });

  it('preserves a client-supplied vendorId (relay-routed Soniox) rather than defaulting it', async () => {
    const store = new InMemoryStore();
    const [enriched] = await enrichUsageEventsForIngest(store, 'u1', [
      baseEvent('stt.stream.tick', { metadata: { vendorId: 'soniox' } }),
    ]);
    // vendor comes from the client's actual route; capability is still authoritative from kind.
    expect(enriched?.metadata).toMatchObject({ vendorId: 'soniox', capability: 'stt.live' });
  });

  it.each(['meta', 'assemblyai'] as const)(
    'reports missing live pricing for %s without substituting a vendor price',
    async (vendorId) => {
      await expect(
        enrichUsageEventsForIngest(new InMemoryStore(), 'u1', [
          baseEvent('stt.stream.tick', { metadata: { vendorId } }),
        ])
      ).rejects.toMatchObject({
        name: 'MissingRateCardError',
        vendorId,
        sku: 'rt_standard',
      });
    }
  );

  it('uses a configured Muse live rate while preserving the usage facts', async () => {
    const store = new InMemoryStore();
    // Synthetic operator-supplied rate, not a published or seeded vendor price.
    const configured = {
      id: 'synthetic-meta-rate',
      provider: 'meta',
      sku: 'rt_standard',
      unit: 'hour',
      unitCostUsd: 0.72,
      effectiveFrom: 0,
      source: 'synthetic-test',
      verifiedAt: 0,
    } as const;
    vi.spyOn(store, 'listRateCards').mockResolvedValue([...SEED_RATE_CARDS, configured]);
    const original = baseEvent('stt.stream.tick', {
      metadata: { vendorId: 'meta' },
      billableSeconds: 120,
    });
    const [enriched] = await enrichUsageEventsForIngest(store, 'u1', [original]);
    expect(enriched).toMatchObject({
      clientEventId: original.clientEventId,
      billableSeconds: 120,
      estCostUsd: 0.024,
      metadata: { vendorId: 'meta', capability: 'stt.live', channel: 'rt_standard' },
    });
    expect(original.estCostUsd).toBe(0);
  });

  it('costs a routed vendor at ITS rate card, not a hardcoded Speechmatics rate (LUM-0062)', async () => {
    const store = new InMemoryStore();
    const [speechmatics, soniox, elevenlabs] = await enrichUsageEventsForIngest(store, 'u1', [
      baseEvent('stt.stream.tick', { billableSeconds: 3600 }),
      baseEvent('stt.stream.tick', { billableSeconds: 3600, metadata: { vendorId: 'soniox' } }),
      baseEvent('stt.stream.tick', {
        billableSeconds: 3600,
        metadata: { vendorId: 'elevenlabs' },
      }),
    ]);
    // No subscription → trial technical profile fallback (standard live accuracy).
    expect(speechmatics?.estCostUsd).toBeCloseTo(0.24, 2);
    expect(soniox?.estCostUsd).toBeCloseTo(0.12, 2);
    expect(elevenlabs?.estCostUsd).toBeCloseTo(0.39, 2);
    expect(soniox?.estCostUsd).not.toBeCloseTo(speechmatics?.estCostUsd ?? 0, 2);
  });
});
