import { z } from 'zod';
import { Count, EpochMs } from './primitives.js';

export const SUBSCRIPTION_STATUSES = ['trialing', 'active', 'past_due', 'canceled'] as const;
export const SubscriptionStatus = z.enum(SUBSCRIPTION_STATUSES);
export type SubscriptionStatus = z.infer<typeof SubscriptionStatus>;

/**
 * A customer's subscription. Pins to a single immutable {@link PlanRevision}
 * (`planRevisionId`) so vendor cost changes never silently alter an active
 * billing period.
 */
export const Subscription = z.object({
  id: z.string().min(1),
  userId: z.string().min(1),
  orgId: z.string().min(1).nullable(),
  paddleSubscriptionId: z.string().min(1).nullable(),
  /** Paddle customer id (`ctm_…`) for portal + saved payment methods. */
  paddleCustomerId: z.string().min(1).nullable().default(null),
  status: SubscriptionStatus,
  planRevisionId: z.string().min(1),
  currentPeriodEnd: EpochMs,
  createdAt: EpochMs,
  canceledAt: EpochMs.nullable(),
});
export type Subscription = z.infer<typeof Subscription>;

/**
 * A one-time demo grant. Abuse-resistant: keyed by user + device fingerprint,
 * claimable once. Sized so the worst case (full consumption) is an acceptable
 * customer-acquisition cost rather than an exploit.
 */
export const TrialGrant = z.object({
  id: z.string().min(1),
  userId: z.string().min(1),
  minutes: Count,
  aiCredits: Count,
  deviceFingerprint: z.string().min(1),
  claimedAt: EpochMs,
});
export type TrialGrant = z.infer<typeof TrialGrant>;
