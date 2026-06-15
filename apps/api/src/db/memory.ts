import {
  DEFAULT_PLAN_REVISIONS,
  type GlobalConfigDefaults,
  SEED_RATE_CARDS,
  type UserConfigOverride,
  secondsToMinutes,
  usdToCredits,
} from '@lumen/billing-core';
import type {
  PlanRevision,
  ProviderRateCard,
  Subscription,
  TrialGrant,
  UsageEvent,
  UsageRollup,
} from '@lumen/shared-contracts';
import type { ControlPlaneStore } from './port.js';

interface UserUsage {
  minutesUsed: number;
  aiCreditsUsed: number;
  seenEventIds: Set<string>;
  periodStart: number;
  periodEnd: number;
}

/**
 * In-memory ControlPlaneStore for tests and local dev. Seeded with the default
 * plan ladder and rate cards. Not for production (no durability, no RLS).
 */
export class InMemoryStore implements ControlPlaneStore {
  private revisions = new Map<string, PlanRevision>();
  private subscriptions = new Map<string, Subscription>();
  private trials = new Map<string, TrialGrant>();
  private usage = new Map<string, UserUsage>();
  private sessions = new Map<string, Set<string>>();
  private overrides = new Map<string, UserConfigOverride>();
  private rateCards: ProviderRateCard[] = [...SEED_RATE_CARDS];
  private webhookIds = new Set<string>();
  private globalDefaults: GlobalConfigDefaults = {};

  constructor(revisions: readonly PlanRevision[] = DEFAULT_PLAN_REVISIONS) {
    for (const r of revisions) this.revisions.set(r.id, r);
  }

  // --- test/seed helpers -------------------------------------------------
  seedSubscription(sub: Subscription): void {
    this.subscriptions.set(sub.userId, sub);
  }
  seedTrial(trial: TrialGrant): void {
    this.trials.set(trial.userId, trial);
  }
  seedOverride(userId: string, override: UserConfigOverride): void {
    this.overrides.set(userId, override);
  }
  setGlobalDefaults(defaults: GlobalConfigDefaults): void {
    this.globalDefaults = defaults;
  }

  // --- plans -------------------------------------------------------------
  async listPlanRevisions(): Promise<PlanRevision[]> {
    return [...this.revisions.values()];
  }
  async getPlanRevision(id: string): Promise<PlanRevision | null> {
    return this.revisions.get(id) ?? null;
  }

  // --- subscriptions -----------------------------------------------------
  async getSubscriptionByUser(userId: string): Promise<Subscription | null> {
    return this.subscriptions.get(userId) ?? null;
  }
  async upsertSubscription(subscription: Subscription): Promise<void> {
    this.subscriptions.set(subscription.userId, subscription);
  }
  async getTrialGrant(userId: string): Promise<TrialGrant | null> {
    return this.trials.get(userId) ?? null;
  }

  // --- usage -------------------------------------------------------------
  private usageFor(userId: string): UserUsage {
    let u = this.usage.get(userId);
    if (!u) {
      u = {
        minutesUsed: 0,
        aiCreditsUsed: 0,
        seenEventIds: new Set(),
        periodStart: 0,
        periodEnd: Number.MAX_SAFE_INTEGER,
      };
      this.usage.set(userId, u);
    }
    return u;
  }

  async getUsageRollup(userId: string): Promise<UsageRollup> {
    const u = this.usageFor(userId);
    return {
      userId,
      periodStart: u.periodStart,
      periodEnd: u.periodEnd,
      minutesUsed: u.minutesUsed,
      aiCreditsUsed: u.aiCreditsUsed,
    };
  }

  async recordUsageEvents(
    userId: string,
    events: readonly UsageEvent[]
  ): Promise<{ accepted: number; duplicates: number }> {
    const u = this.usageFor(userId);
    let accepted = 0;
    let duplicates = 0;
    for (const e of events) {
      if (u.seenEventIds.has(e.clientEventId)) {
        duplicates += 1;
        continue;
      }
      u.seenEventIds.add(e.clientEventId);
      accepted += 1;
      if (e.kind === 'stt.stream.tick' || e.kind === 'stt.batch.complete') {
        u.minutesUsed += secondsToMinutes(e.billableSeconds ?? 0);
      } else {
        u.aiCreditsUsed += usdToCredits(e.estCostUsd);
      }
    }
    return { accepted, duplicates };
  }

  // --- concurrency -------------------------------------------------------
  async getActiveSessionCount(userId: string): Promise<number> {
    return this.sessions.get(userId)?.size ?? 0;
  }
  async openSession(userId: string, sessionId: string): Promise<void> {
    const set = this.sessions.get(userId) ?? new Set<string>();
    set.add(sessionId);
    this.sessions.set(userId, set);
  }
  async closeSession(userId: string, sessionId: string): Promise<void> {
    this.sessions.get(userId)?.delete(sessionId);
  }

  // --- config ------------------------------------------------------------
  async getGlobalConfigDefaults(): Promise<GlobalConfigDefaults> {
    return this.globalDefaults;
  }
  async getUserConfigOverride(userId: string): Promise<UserConfigOverride | null> {
    return this.overrides.get(userId) ?? null;
  }

  // --- rate cards --------------------------------------------------------
  async listRateCards(): Promise<ProviderRateCard[]> {
    return [...this.rateCards];
  }

  // --- webhook idempotency ----------------------------------------------
  async hasProcessedWebhook(eventId: string): Promise<boolean> {
    return this.webhookIds.has(eventId);
  }
  async markWebhookProcessed(eventId: string): Promise<void> {
    this.webhookIds.add(eventId);
  }
}
