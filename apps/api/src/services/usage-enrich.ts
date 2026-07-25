import {
  batchSkuForAccuracy,
  liveSkuForAccuracy,
  makeRateLookup,
  sttCostUsd,
} from '@lumen/billing-core';
import type {
  AccuracyMode,
  Capability,
  ProviderRateCard,
  UsageEvent,
  VendorId,
} from '@lumen/shared-contracts';
import type { ControlPlaneStore } from '../db/port.js';
import { buildEffectiveConfig } from './config.js';

const STT_KINDS = new Set<string>(['stt.stream.tick', 'stt.batch.complete']);
const LLM_KINDS = new Set<string>([
  'recap.complete',
  'chat.complete',
  'chat.cross_meeting.complete',
]);

/**
 * The capability a usage kind consumed — authoritative from the kind, so usage
 * can be grouped by purpose even as the serving vendor changes (LUM-0043).
 */
function capabilityForKind(kind: string): Capability | undefined {
  switch (kind) {
    case 'stt.stream.tick':
      return 'stt.live';
    case 'stt.batch.complete':
      return 'stt.batch';
    case 'recap.complete':
      return 'llm.recap';
    case 'chat.complete':
      return 'llm.chat';
    default:
      return undefined;
  }
}
const STT_SKUS = new Set<string>([
  'rt_standard',
  'rt_enhanced',
  'batch_standard',
  'batch_enhanced',
]);

function llmRates(cards: readonly ProviderRateCard[], model: string) {
  const sku = `llm:${model}`;
  const inCard = cards.find(
    (c) => c.provider === 'assemblyai' && c.sku === sku && c.unit === 'mtok_in'
  );
  const outCard = cards.find(
    (c) => c.provider === 'assemblyai' && c.sku === sku && c.unit === 'mtok_out'
  );
  return { inRate: inCard?.unitCostUsd ?? 0, outRate: outCard?.unitCostUsd ?? 0 };
}

function llmCostUsd(inTokens: number, outTokens: number, inRate: number, outRate: number): number {
  return (inTokens / 1_000_000) * inRate + (outTokens / 1_000_000) * outRate;
}

/** Authoritative server-side COGS for ingested usage (desktop sends estCostUsd=0 for STT). */
export async function enrichUsageEventsForIngest(
  store: ControlPlaneStore,
  userId: string,
  events: readonly UsageEvent[]
): Promise<UsageEvent[]> {
  if (events.length === 0) return [];
  const [config, cards] = await Promise.all([
    buildEffectiveConfig(store, userId),
    store.listRateCards(),
  ]);
  const liveAccuracy = config.liveAccuracy.value;
  const batchAccuracy = config.batchAccuracy.value;
  const rates = makeRateLookup(cards);

  return events.map((event) => {
    const baseMetadata = event.metadata ?? {};
    if (STT_KINDS.has(event.kind)) {
      const seconds = event.billableSeconds ?? 0;
      if (seconds <= 0) return event;
      const accuracy: AccuracyMode =
        event.kind === 'stt.batch.complete' ? batchAccuracy : liveAccuracy;
      const channel =
        event.kind === 'stt.batch.complete'
          ? batchSkuForAccuracy(accuracy)
          : liveSkuForAccuracy(accuracy);
      // Prefer the vendor the client actually used (desktop stamps
      // `metadata.vendorId` from `active_backend()` for live ticks — relay may
      // route Soniox/ElevenLabs); default to Speechmatics for legacy rows /
      // batch, which has no multi-vendor routing yet. Cost is computed at the
      // SAME vendor so managed-live COGS/margin reflect the routed vendor, not
      // a hardcoded Speechmatics rate (LUM-0062).
      const vendorId = (baseMetadata.vendorId ?? 'speechmatics') as VendorId;
      const estCostUsd =
        event.estCostUsd > 0 ? event.estCostUsd : sttCostUsd(seconds, rates(vendorId, channel));
      return {
        ...event,
        estCostUsd,
        metadata: {
          ...baseMetadata,
          provider: 'speechmatics' as const,
          // `capability` is authoritative from the kind. (LUM-0043)
          vendorId,
          capability: capabilityForKind(event.kind),
          channel,
          accuracy,
          region: config.region.value,
        },
      };
    }
    if (LLM_KINDS.has(event.kind)) {
      const inTokens = event.inTokens ?? 0;
      const outTokens = event.outTokens ?? 0;
      if (inTokens === 0 && outTokens === 0 && event.estCostUsd > 0) return event;
      const model = event.kind === 'recap.complete' ? config.recapModel : config.chatModel;
      const { inRate, outRate } = llmRates(cards, model);
      let estCostUsd = event.estCostUsd;
      if (estCostUsd <= 0) {
        estCostUsd = llmCostUsd(inTokens, outTokens, inRate, outRate);
        if (estCostUsd === 0) estCostUsd = 0.01;
      }
      return {
        ...event,
        estCostUsd,
        metadata: {
          ...baseMetadata,
          provider: 'assemblyai' as const,
          vendorId: (baseMetadata.vendorId ?? 'assemblyai') as VendorId,
          capability: capabilityForKind(event.kind),
          channel: `llm:${model}`,
          model,
        },
      };
    }
    return event;
  });
}

/** Map aggregated row channel (or legacy kind fallback) to a billable Speechmatics SKU. */
export function resolveUsageRowChannel(
  kind: string,
  channel: string | null | undefined,
  accuracy: AccuracyMode = 'enhanced'
): string | null {
  if (channel && STT_SKUS.has(channel)) return channel;
  if (kind === 'stt.stream.tick') return liveSkuForAccuracy(accuracy);
  if (kind === 'stt.batch.complete') return batchSkuForAccuracy(accuracy);
  if (LLM_KINDS.has(kind) && channel?.startsWith('llm:')) return channel;
  if (LLM_KINDS.has(kind)) return kind.replace('.complete', '');
  return null;
}

export function recomputeUsageRowCostUsd(
  row: {
    kind: string;
    billableSeconds: number;
    inTokens: number;
    outTokens: number;
    estCostUsd: number;
    eventCount: number;
    channel?: string | null;
  },
  rates: ReturnType<typeof makeRateLookup>,
  accuracy: AccuracyMode = 'enhanced'
): number {
  if (row.estCostUsd > 0) return row.estCostUsd;
  const channel = resolveUsageRowChannel(row.kind, row.channel, accuracy);
  if (channel && STT_SKUS.has(channel) && row.billableSeconds > 0) {
    return sttCostUsd(row.billableSeconds, rates('speechmatics', channel));
  }
  if (LLM_KINDS.has(row.kind) && row.eventCount > 0) {
    return row.estCostUsd;
  }
  return 0;
}
