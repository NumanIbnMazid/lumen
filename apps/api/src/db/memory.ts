import {
  DEFAULT_PLAN_REVISIONS,
  type GlobalConfigDefaults,
  SEED_RATE_CARDS,
  type UserConfigOverride,
  secondsToMinutes,
  usdToCredits,
} from '@lumen/billing-core';
import type {
  AppUser,
  AuditLogEntry,
  PlanRevision,
  PricingAlert,
  PricingMonitorStatus,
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
  private pricingAlerts = new Map<string, PricingAlert>();
  private pricingMonitorLastRunAt: number | null = null;
  private pricingMonitorMeta: {
    cardsChecked: number;
    driftsDetected: number;
    referenceSource: string;
  } = { cardsChecked: 0, driftsDetected: 0, referenceSource: 'catalog' };
  private pricingMonitorIntervalMs = 86_400_000;
  private webhookIds = new Set<string>();
  private globalDefaults: GlobalConfigDefaults = {};
  private appUsers = new Map<string, AppUser>();
  private auditLog: AuditLogEntry[] = [];
  private auditSeq = 1;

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
  async upsertPlanRevision(revision: PlanRevision): Promise<void> {
    this.revisions.set(revision.id, revision);
  }

  async deletePlanRevision(id: string): Promise<{ deleted: boolean; reason?: string }> {
    if (!this.revisions.has(id)) return { deleted: false, reason: 'not_found' };
    const inUse = [...this.subscriptions.values()].some((s) => s.planRevisionId === id);
    if (inUse) return { deleted: false, reason: 'in_use_by_subscriptions' };
    this.revisions.delete(id);
    return { deleted: true };
  }

  async listAppUsers(): Promise<AppUser[]> {
    return [...this.appUsers.values()];
  }
  async getAppUser(userId: string): Promise<AppUser | null> {
    return this.appUsers.get(userId) ?? null;
  }
  async upsertAppUser(user: AppUser): Promise<void> {
    this.appUsers.set(user.id, user);
  }
  async setAppUserStatus(userId: string, status: AppUser['status']): Promise<void> {
    const user = this.appUsers.get(userId);
    if (user) this.appUsers.set(userId, { ...user, status });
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
  async getTrialByDeviceFingerprint(fingerprint: string): Promise<TrialGrant | null> {
    for (const t of this.trials.values()) {
      if (t.deviceFingerprint === fingerprint) return t;
    }
    return null;
  }
  async upsertTrialGrant(grant: TrialGrant): Promise<void> {
    this.trials.set(grant.userId, grant);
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
  async setGlobalConfigDefaults(defaults: GlobalConfigDefaults): Promise<void> {
    this.globalDefaults = defaults;
  }
  async getUserConfigOverride(userId: string): Promise<UserConfigOverride | null> {
    return this.overrides.get(userId) ?? null;
  }
  async setUserConfigOverride(userId: string, override: UserConfigOverride): Promise<void> {
    this.overrides.set(userId, override);
  }

  async listSubscriptions(): Promise<Subscription[]> {
    return [...this.subscriptions.values()];
  }

  async listTrialGrants(): Promise<TrialGrant[]> {
    return [...this.trials.values()];
  }

  // --- rate cards --------------------------------------------------------
  async listRateCards(): Promise<ProviderRateCard[]> {
    return [...this.rateCards];
  }

  async updateRateCard(card: ProviderRateCard): Promise<void> {
    const idx = this.rateCards.findIndex((c) => c.id === card.id);
    if (idx >= 0) this.rateCards[idx] = card;
  }

  async deleteRateCard(id: string): Promise<boolean> {
    const before = this.rateCards.length;
    this.rateCards = this.rateCards.filter((c) => c.id !== id);
    return this.rateCards.length < before;
  }

  async listPricingAlerts(): Promise<PricingAlert[]> {
    return [...this.pricingAlerts.values()].sort((a, b) => b.detectedAt - a.detectedAt);
  }

  async getPricingAlert(id: string): Promise<PricingAlert | null> {
    return this.pricingAlerts.get(id) ?? null;
  }

  async upsertPricingAlert(alert: PricingAlert): Promise<void> {
    this.pricingAlerts.set(alert.id, alert);
  }

  async deletePricingAlert(id: string): Promise<boolean> {
    return this.pricingAlerts.delete(id);
  }

  async getPricingMonitorStatus(): Promise<PricingMonitorStatus> {
    const pending = [...this.pricingAlerts.values()].filter((a) => a.status === 'pending').length;
    return {
      lastRunAt: this.pricingMonitorLastRunAt,
      intervalMs: this.pricingMonitorIntervalMs,
      referenceSource: this.pricingMonitorMeta.referenceSource,
      cardsChecked: this.pricingMonitorMeta.cardsChecked,
      pendingAlertCount: pending,
      driftsDetectedLastRun: this.pricingMonitorMeta.driftsDetected,
    };
  }

  async setPricingMonitorLastRun(
    at: number,
    meta: { cardsChecked: number; driftsDetected: number; referenceSource: string }
  ): Promise<void> {
    this.pricingMonitorLastRunAt = at;
    this.pricingMonitorMeta = meta;
  }

  setPricingMonitorIntervalMs(ms: number): void {
    this.pricingMonitorIntervalMs = ms;
  }

  // --- webhook idempotency ----------------------------------------------
  async hasProcessedWebhook(eventId: string): Promise<boolean> {
    return this.webhookIds.has(eventId);
  }
  async markWebhookProcessed(eventId: string): Promise<void> {
    this.webhookIds.add(eventId);
  }

  async appendAudit(entry: {
    actorUserId: string | null;
    action: string;
    target: string | null;
    detail: Record<string, unknown> | null;
  }): Promise<void> {
    this.auditLog.unshift({
      id: this.auditSeq++,
      actorUserId: entry.actorUserId,
      action: entry.action,
      target: entry.target,
      detail: entry.detail,
      createdAt: Date.now(),
    });
  }

  async listAuditLog(limit = 100): Promise<AuditLogEntry[]> {
    return this.auditLog.slice(0, limit);
  }
}
