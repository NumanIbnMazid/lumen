import { z } from 'zod';
import { Count, EpochMs, UsdAmount } from './primitives.js';
import { AccuracyMode } from './primitives.js';
import { Provider } from './providers.js';
import { Capability, VendorId } from './vendor-routing.js';

/**
 * Append-only usage facts emitted by the desktop client and (authoritatively)
 * recorded server-side. `clientEventId` makes ingestion idempotent so retries
 * and offline-flush bursts never double-bill.
 */
export const USAGE_EVENT_KINDS = [
  'stt.stream.tick',
  'stt.batch.complete',
  'recap.complete',
  'chat.complete',
  'chat.cross_meeting.complete',
] as const;
export const UsageEventKind = z.enum(USAGE_EVENT_KINDS);
export type UsageEventKind = z.infer<typeof UsageEventKind>;

export const UsageEventMetadata = z.object({
  /**
   * Legacy provider enum kept for backward compatibility with existing rows.
   * New rows should prefer `vendorId` + `capability` so vendors are open and
   * usage can be grouped by purpose even when multiple vendors serve one flow.
   */
  provider: Provider.optional(),
  vendorId: VendorId.optional(),
  capability: Capability.optional(),
  channel: z.string().optional(),
  accuracy: AccuracyMode.optional(),
  model: z.string().optional(),
  region: z.string().optional(),
  sessionId: z.string().optional(),
});
export type UsageEventMetadata = z.infer<typeof UsageEventMetadata>;

export const UsageEvent = z.object({
  clientEventId: z.string().uuid(),
  userId: z.string().min(1),
  kind: UsageEventKind,
  meetingId: z.string().min(1).nullable(),
  /** Billable audio seconds for STT events. */
  billableSeconds: Count.nullish(),
  /** LLM input/output tokens for recap/chat events. */
  inTokens: Count.nullish(),
  outTokens: Count.nullish(),
  /** Client-estimated cost; server recomputes from rate cards as truth. */
  estCostUsd: UsdAmount,
  createdAt: EpochMs,
  /** Server-enriched SKU / model context for operator dashboards. */
  metadata: UsageEventMetadata.optional(),
});
export type UsageEvent = z.infer<typeof UsageEvent>;

/** A batch of events sent to `/usage/ingest`. */
export const UsageIngestRequest = z.object({
  events: z.array(UsageEvent).min(1).max(500),
});
export type UsageIngestRequest = z.infer<typeof UsageIngestRequest>;

/** Per-user, per-period aggregate for fast quota checks. */
export const UsageRollup = z.object({
  userId: z.string().min(1),
  periodStart: EpochMs,
  periodEnd: EpochMs,
  minutesUsed: Count,
  aiCreditsUsed: Count,
});
export type UsageRollup = z.infer<typeof UsageRollup>;
