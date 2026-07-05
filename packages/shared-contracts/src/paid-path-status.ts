import { z } from 'zod';
import { Count, EpochMs } from './primitives.js';
import { SubscriptionStatus } from './subscription.js';

/**
 * Per-user readiness of the ONE paid path (capture → transcript → correction →
 * sync). A single authed read the desktop first-run and support can use to see,
 * capability by capability, what is enabled for this user and why anything is
 * blocked. Reasons mirror the server's EnforcementDecision.reason so UI copy and
 * telemetry stay aligned with the real gates.
 */
export const PAID_PATH_CAPABILITIES = [
  'capture',
  'transcript.batch',
  'transcript.ai',
  'correction.sync',
] as const;
export const PaidPathCapabilityKey = z.enum(PAID_PATH_CAPABILITIES);
export type PaidPathCapabilityKey = z.infer<typeof PaidPathCapabilityKey>;

export const PaidPathLevel = z.enum(['ok', 'warn', 'blocked']);
export type PaidPathLevel = z.infer<typeof PaidPathLevel>;

export const PaidPathCapabilityStatus = z.object({
  key: PaidPathCapabilityKey,
  label: z.string().min(1),
  enabled: z.boolean(),
  level: PaidPathLevel,
  /** Stable machine reason (mirrors EnforcementDecision.reason). */
  reason: z.string().min(1),
});
export type PaidPathCapabilityStatus = z.infer<typeof PaidPathCapabilityStatus>;

export const PaidPathStatus = z.object({
  userId: z.string().min(1),
  planSlug: z.string().min(1),
  status: SubscriptionStatus,
  generatedAt: EpochMs,
  minutesRemaining: Count,
  aiCreditsRemaining: Count,
  capabilities: z.array(PaidPathCapabilityStatus),
});
export type PaidPathStatus = z.infer<typeof PaidPathStatus>;
