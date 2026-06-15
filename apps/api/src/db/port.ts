import type { GlobalConfigDefaults, UserConfigOverride } from '@lumen/billing-core';
import type {
  PlanRevision,
  ProviderRateCard,
  Subscription,
  TrialGrant,
  UsageEvent,
  UsageRollup,
} from '@lumen/shared-contracts';

/**
 * The control-plane persistence port. The HTTP layer and services depend only
 * on this interface, so the in-memory store (tests/dev) and a Postgres-backed
 * store (production) are interchangeable. Postgres RLS enforces tenant scoping;
 * this interface assumes the caller has already authenticated the user.
 */
export interface ControlPlaneStore {
  // Plans
  listPlanRevisions(): Promise<PlanRevision[]>;
  getPlanRevision(id: string): Promise<PlanRevision | null>;

  // Subscriptions / trial
  getSubscriptionByUser(userId: string): Promise<Subscription | null>;
  upsertSubscription(subscription: Subscription): Promise<void>;
  getTrialGrant(userId: string): Promise<TrialGrant | null>;

  // Usage
  getUsageRollup(userId: string): Promise<UsageRollup>;
  /**
   * Append usage events idempotently. Returns how many were newly accepted vs
   * ignored as duplicates (matched on (userId, clientEventId)).
   */
  recordUsageEvents(
    userId: string,
    events: readonly UsageEvent[]
  ): Promise<{ accepted: number; duplicates: number }>;

  // Concurrency (per-tenant live session caps below vendor limits)
  getActiveSessionCount(userId: string): Promise<number>;
  openSession(userId: string, sessionId: string): Promise<void>;
  closeSession(userId: string, sessionId: string): Promise<void>;

  // Managed config
  getGlobalConfigDefaults(): Promise<GlobalConfigDefaults>;
  getUserConfigOverride(userId: string): Promise<UserConfigOverride | null>;

  // Provider rate cards
  listRateCards(): Promise<ProviderRateCard[]>;

  // Webhook idempotency
  hasProcessedWebhook(eventId: string): Promise<boolean>;
  markWebhookProcessed(eventId: string): Promise<void>;
}
