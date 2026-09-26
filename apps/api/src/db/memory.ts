import { randomUUID } from 'node:crypto';
import {
  DEFAULT_PLAN_REVISIONS,
  type GlobalConfigDefaults,
  SEED_RATE_CARDS,
  type UserConfigOverride,
} from '@lumen/billing-core';
import type {
  AnnotationKind,
  ApiCallLogEntry,
  ApiCallLogListResponse,
  ApiCallLogQuery,
  AppUser,
  AuditLogEntry,
  BillingTransaction,
  ConfigRolloutJob,
  NamedSpeaker,
  NamedSpeakerWrite,
  PlanRevision,
  PricingAlert,
  PricingMonitorStatus,
  ProviderRateCard,
  SpeakerCorrection,
  SpeakerCorrectionWrite,
  Subscription,
  TranscriptAnnotation,
  TranscriptAnnotationWrite,
  TrialGrant,
  UsageAdjustmentTotals,
  UsageAdminAdjustment,
  UsageEvent,
  UsageRollup,
  VendorBillingSnapshot,
  VendorRoutingPolicy,
} from '@lumen/shared-contracts';
import { billingTransactionFromSubscription } from '../billing/transaction-map.js';
import { usageDeltasFromEvent } from '../services/usage-rollup.js';
import {
  type ControlPlaneStore,
  type LiveSessionReservation,
  type RateCardAuditInput,
  type RoutingPolicyApplyResult,
  type RoutingPolicySnapshot,
  STALE_LIVE_SESSION_TTL_MS,
} from './port.js';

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
  /** userId → active lifecycle; generation prevents stale close/reopen finalization. */
  private sessions = new Map<
    string,
    Map<string, { lastSeenAt: number; vendor: string | null; generation: string }>
  >();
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
  private routingPolicy: unknown | null = null;
  private routingPolicyRevision = 0;
  private appUsers = new Map<string, AppUser>();
  private auditLog: AuditLogEntry[] = [];
  private auditSeq = 1;
  private usageAdjustments: UsageAdminAdjustment[] = [];
  private usageAdjustmentSeq = 1;
  private billingTransactions = new Map<string, BillingTransaction>();
  private usageEventLog: UsageEvent[] = [];
  private vendorSnapshots: VendorBillingSnapshot[] = [];
  private apiCallLogs: ApiCallLogEntry[] = [];
  private configRollouts = new Map<string, ConfigRolloutJob>();
  /** Keyed `${userId}:${correctionId}` — corrections are per-user rows. */
  private speakerCorrections = new Map<string, SpeakerCorrection>();
  /** Keyed `${userId}:${speakerId}` — named-speaker profiles are per-user rows. */
  private namedSpeakers = new Map<string, NamedSpeaker>();

  private transcriptAnnotations = new Map<string, TranscriptAnnotation>();

  constructor(revisions: readonly PlanRevision[] = DEFAULT_PLAN_REVISIONS) {
    for (const r of revisions) this.revisions.set(r.id, r);
  }

  // --- test/seed helpers -------------------------------------------------
  seedSubscription(sub: Subscription): void {
    this.subscriptions.set(sub.userId, sub);
    const plan = this.revisions.get(sub.planRevisionId);
    if (plan) {
      const txn = billingTransactionFromSubscription({
        subscription: sub,
        plan,
        nowMs: sub.createdAt,
        transactionId: `seed_${sub.paddleSubscriptionId ?? sub.id}`,
      });
      const key = txn.paddleTransactionId ?? txn.id;
      this.billingTransactions.set(key, txn);
    }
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
  async setAppUserByokEnabled(userId: string, enabled: boolean): Promise<void> {
    const user = this.appUsers.get(userId);
    if (user) this.appUsers.set(userId, { ...user, byokEnabled: enabled });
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
  ): Promise<{ accepted: number; duplicates: number; ackedIds: string[] }> {
    const u = this.usageFor(userId);
    let accepted = 0;
    let duplicates = 0;
    const ackedIds: string[] = [];
    for (const e of events) {
      if (u.seenEventIds.has(e.clientEventId)) {
        duplicates += 1;
        ackedIds.push(e.clientEventId);
        continue;
      }
      u.seenEventIds.add(e.clientEventId);
      ackedIds.push(e.clientEventId);
      accepted += 1;
      this.usageEventLog.push({ ...e, userId });
      const { minutes, aiCredits } = usageDeltasFromEvent(e);
      u.minutesUsed += minutes;
      u.aiCreditsUsed += aiCredits;
    }
    return { accepted, duplicates, ackedIds };
  }

  async countUsageEventsBefore(beforeMs: number): Promise<number> {
    return this.usageEventLog.filter((e) => e.createdAt < beforeMs).length;
  }

  async countApiCallLogsBefore(beforeMs: number): Promise<number> {
    return this.apiCallLogs.filter((r) => r.createdAt < beforeMs).length;
  }

  async countAuditLogsBefore(beforeMs: number): Promise<number> {
    return this.auditLog.filter((a) => a.createdAt < beforeMs).length;
  }

  async getUsageAdjustmentTotals(
    userId: string,
    periodStart: number,
    _periodEnd: number
  ): Promise<UsageAdjustmentTotals> {
    const totals: UsageAdjustmentTotals = {
      bonusMinutes: 0,
      bonusAiCredits: 0,
      reducedMinutes: 0,
      reducedAiCredits: 0,
    };
    for (const row of this.usageAdjustments) {
      if (row.userId !== userId) continue;
      // LUM-0238: match by the window's stable identity — period_start alone.
      // A lagged subscription period has its end extended to "now" on every
      // read, so an adjustment stamped with that moving end could never be
      // matched again by exact equality. period_start does not move during
      // lag, and changes when the period genuinely rolls, so old grants age
      // out of the new window exactly when they should.
      if (row.periodStart !== periodStart) continue;
      if (row.direction === 'bonus') {
        totals.bonusMinutes += row.minutes;
        totals.bonusAiCredits += row.aiCredits;
      } else {
        totals.reducedMinutes += row.minutes;
        totals.reducedAiCredits += row.aiCredits;
      }
    }
    return totals;
  }

  async recordUsageAdjustment(args: {
    userId: string;
    periodStart: number;
    periodEnd: number;
    direction: UsageAdminAdjustment['direction'];
    minutes: number;
    aiCredits: number;
    actorUserId: string | null;
  }): Promise<UsageAdminAdjustment> {
    const row: UsageAdminAdjustment = {
      id: `adj_${this.usageAdjustmentSeq++}`,
      userId: args.userId,
      periodStart: args.periodStart,
      periodEnd: args.periodEnd,
      direction: args.direction,
      minutes: args.minutes,
      aiCredits: args.aiCredits,
      actorUserId: args.actorUserId,
      createdAt: Date.now(),
    };
    this.usageAdjustments.push(row);
    return row;
  }

  async listUsageAdjustmentsInRange(fromMs: number, toMs: number): Promise<UsageAdminAdjustment[]> {
    return this.usageAdjustments.filter((a) => a.createdAt >= fromMs && a.createdAt < toMs);
  }

  async upsertBillingTransaction(transaction: BillingTransaction): Promise<void> {
    const key = transaction.paddleTransactionId ?? transaction.id;
    this.billingTransactions.set(key, transaction);
  }

  async listBillingTransactions(args: {
    fromMs?: number;
    toMs?: number;
    userId?: string;
    status?: BillingTransaction['status'];
    limit?: number;
  }): Promise<BillingTransaction[]> {
    let rows = [...this.billingTransactions.values()];
    const fromMs = args.fromMs;
    const toMs = args.toMs;
    if (fromMs !== undefined) rows = rows.filter((t) => t.occurredAt >= fromMs);
    if (toMs !== undefined) rows = rows.filter((t) => t.occurredAt < toMs);
    if (args.userId) rows = rows.filter((t) => t.userId === args.userId);
    if (args.status) rows = rows.filter((t) => t.status === args.status);
    rows.sort((a, b) => b.occurredAt - a.occurredAt);
    const limit = args.limit ?? 500;
    return rows.slice(0, limit);
  }

  // --- concurrency -------------------------------------------------------
  /** Drop sessions with no heartbeat within the TTL; return the live map. */
  private liveSessions(
    userId: string
  ): Map<string, { lastSeenAt: number; vendor: string | null; generation: string }> {
    const map =
      this.sessions.get(userId) ??
      new Map<string, { lastSeenAt: number; vendor: string | null; generation: string }>();
    const cutoff = Date.now() - STALE_LIVE_SESSION_TTL_MS;
    for (const [sid, session] of map) {
      if (session.lastSeenAt < cutoff) map.delete(sid);
    }
    this.sessions.set(userId, map);
    return map;
  }
  async getActiveSessionCount(userId: string): Promise<number> {
    return this.liveSessions(userId).size;
  }
  async getActiveSessionCounts(userIds: string[]): Promise<Map<string, number>> {
    const out = new Map<string, number>();
    for (const id of userIds) {
      const n = this.liveSessions(id).size;
      if (n > 0) out.set(id, n);
    }
    return out;
  }
  async openSession(userId: string, sessionId: string): Promise<void> {
    this.liveSessions(userId).set(sessionId, {
      lastSeenAt: Date.now(),
      vendor: null,
      generation: randomUUID(),
    });
  }
  async bumpSession(userId: string, sessionId: string): Promise<void> {
    const map = this.sessions.get(userId);
    const session = map?.get(sessionId);
    if (session) session.lastSeenAt = Date.now();
  }
  async tryOpenSession(
    userId: string,
    sessionId: string,
    concurrencyLimit: number
  ): Promise<LiveSessionReservation | null> {
    const limit = Math.max(0, Math.floor(concurrencyLimit));
    if (limit <= 0) return null;
    // Reap dead sessions first so an orphaned slot can't block the account.
    const map = this.liveSessions(userId);
    const existing = map.get(sessionId);
    if (existing) {
      existing.lastSeenAt = Date.now(); // reconnect: refresh liveness
      return {
        state: 'refreshed',
        generation: existing.generation,
        vendor: existing.vendor,
      };
    }
    if (map.size >= limit) return null;
    const generation = randomUUID();
    map.set(sessionId, { lastSeenAt: Date.now(), vendor: null, generation });
    return { state: 'opened', generation };
  }
  async finalizeSessionGrant(
    userId: string,
    sessionId: string,
    generation: string,
    vendor: string
  ): Promise<string | null> {
    const session = this.liveSessions(userId).get(sessionId);
    if (!session || session.generation !== generation) return null;
    session.vendor ??= vendor;
    // Provisioning can consume most of the reservation TTL. A usable grant
    // starts a fresh heartbeat lease at the successful finalization boundary.
    session.lastSeenAt = Date.now();
    return session.vendor;
  }
  async closeSession(userId: string, sessionId: string): Promise<void> {
    this.sessions.get(userId)?.delete(sessionId);
  }
  async closeSessionGeneration(
    userId: string,
    sessionId: string,
    generation: string
  ): Promise<void> {
    const session = this.sessions.get(userId)?.get(sessionId);
    if (session?.generation === generation) {
      this.sessions.get(userId)?.delete(sessionId);
    }
  }

  // --- config ------------------------------------------------------------
  async getGlobalConfigDefaults(): Promise<GlobalConfigDefaults> {
    return this.globalDefaults;
  }
  async setGlobalConfigDefaults(defaults: GlobalConfigDefaults): Promise<void> {
    this.globalDefaults = defaults;
  }
  async getRoutingPolicySnapshot(): Promise<RoutingPolicySnapshot> {
    return {
      revision: this.routingPolicyRevision,
      policy: this.routingPolicy === null ? null : structuredClone(this.routingPolicy),
    };
  }

  async initializeRoutingPolicy(policy: VendorRoutingPolicy): Promise<boolean> {
    if (this.routingPolicy !== null) return false;
    this.routingPolicy = structuredClone(policy);
    this.routingPolicyRevision = policy.version;
    return true;
  }

  async applyRoutingPolicy(args: {
    expectedRevision: number;
    policy: VendorRoutingPolicy;
    audit: {
      actorUserId: string | null;
      action: 'routing_policy.update' | 'routing_policy.repair';
      target: string;
      detail: Record<string, unknown>;
    };
  }): Promise<RoutingPolicyApplyResult> {
    if (this.routingPolicyRevision !== args.expectedRevision) {
      return { status: 'conflict', currentRevision: this.routingPolicyRevision };
    }
    if (args.policy.version !== args.expectedRevision + 1) {
      throw new Error('routing policy version must advance exactly once');
    }
    const nextPolicy = structuredClone(args.policy);
    const auditDetail = structuredClone(args.audit.detail);
    this.routingPolicy = nextPolicy;
    this.routingPolicyRevision = nextPolicy.version;
    this.auditLog.unshift({
      id: this.auditSeq++,
      actorUserId: args.audit.actorUserId,
      action: args.audit.action,
      target: args.audit.target,
      detail: auditDetail,
      createdAt: Date.now(),
    });
    return { status: 'applied', revision: this.routingPolicyRevision };
  }
  async getUserConfigOverride(userId: string): Promise<UserConfigOverride | null> {
    return this.overrides.get(userId) ?? null;
  }
  async setUserConfigOverride(userId: string, override: UserConfigOverride): Promise<void> {
    this.overrides.set(userId, override);
  }
  async clearUserConfigOverride(userId: string): Promise<void> {
    this.overrides.delete(userId);
  }

  async aggregateUsageInRange(
    sinceMs: number,
    untilMs: number
  ): Promise<
    Array<{
      kind: string;
      eventCount: number;
      billableSeconds: number;
      inTokens: number;
      outTokens: number;
      estCostUsd: number;
      channel?: string | null;
    }>
  > {
    const byKey = new Map<
      string,
      {
        kind: string;
        channel: string | null;
        eventCount: number;
        billableSeconds: number;
        inTokens: number;
        outTokens: number;
        estCostUsd: number;
      }
    >();
    for (const e of this.usageEventLog) {
      if (e.createdAt < sinceMs || e.createdAt >= untilMs) continue;
      const channel = e.metadata?.channel ?? null;
      const key = `${e.kind}|${channel ?? ''}`;
      const row = byKey.get(key) ?? {
        kind: e.kind,
        channel,
        eventCount: 0,
        billableSeconds: 0,
        inTokens: 0,
        outTokens: 0,
        estCostUsd: 0,
      };
      row.eventCount += 1;
      row.billableSeconds += e.billableSeconds ?? 0;
      row.inTokens += e.inTokens ?? 0;
      row.outTokens += e.outTokens ?? 0;
      row.estCostUsd += e.estCostUsd;
      byKey.set(key, row);
    }
    return [...byKey.values()];
  }

  async aggregateUsageSince(sinceMs: number): Promise<
    Array<{
      kind: string;
      eventCount: number;
      billableSeconds: number;
      inTokens: number;
      outTokens: number;
      estCostUsd: number;
    }>
  > {
    const byKind = new Map<
      string,
      {
        kind: string;
        eventCount: number;
        billableSeconds: number;
        inTokens: number;
        outTokens: number;
        estCostUsd: number;
      }
    >();
    for (const e of this.usageEventLog) {
      if (e.createdAt < sinceMs) continue;
      const row = byKind.get(e.kind) ?? {
        kind: e.kind,
        eventCount: 0,
        billableSeconds: 0,
        inTokens: 0,
        outTokens: 0,
        estCostUsd: 0,
      };
      row.eventCount += 1;
      row.billableSeconds += e.billableSeconds ?? 0;
      row.inTokens += e.inTokens ?? 0;
      row.outTokens += e.outTokens ?? 0;
      row.estCostUsd += e.estCostUsd;
      byKind.set(e.kind, row);
    }
    return [...byKind.values()];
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

  async createLiveRateCard(card: ProviderRateCard, audit: RateCardAuditInput): Promise<boolean> {
    if (
      this.rateCards.some(
        (existing) =>
          existing.id === card.id ||
          (existing.provider === card.provider && existing.sku === card.sku)
      )
    )
      return false;
    const nextCards = [...this.rateCards, structuredClone(card)];
    const nextAudit = [
      { ...structuredClone(audit), id: this.auditSeq, createdAt: Date.now() },
      ...this.auditLog,
    ];
    this.rateCards = nextCards;
    this.auditLog = nextAudit;
    this.auditSeq++;
    return true;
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
  async claimWebhook(eventId: string): Promise<boolean> {
    if (this.webhookIds.has(eventId)) return false;
    this.webhookIds.add(eventId);
    return true;
  }
  async releaseWebhookClaim(eventId: string): Promise<void> {
    this.webhookIds.delete(eventId);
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

  async upsertVendorBillingSnapshot(snapshot: VendorBillingSnapshot): Promise<void> {
    const idx = this.vendorSnapshots.findIndex((s) => s.id === snapshot.id);
    if (idx >= 0) this.vendorSnapshots[idx] = snapshot;
    else this.vendorSnapshots.push(snapshot);
  }

  async listVendorBillingSnapshots(args: {
    periodStart: number;
    periodEnd: number;
  }): Promise<VendorBillingSnapshot[]> {
    return this.vendorSnapshots.filter(
      (s) => s.periodStart < args.periodEnd && s.periodEnd > args.periodStart
    );
  }

  async upsertConfigRollout(job: ConfigRolloutJob): Promise<void> {
    this.configRollouts.set(job.id, job);
  }

  async getConfigRollout(id: string): Promise<ConfigRolloutJob | null> {
    return this.configRollouts.get(id) ?? null;
  }

  async listConfigRollouts(limit = 50): Promise<ConfigRolloutJob[]> {
    return [...this.configRollouts.values()]
      .sort((a, b) => b.updatedAt - a.updatedAt)
      .slice(0, limit);
  }

  async appendApiCallLog(entry: ApiCallLogEntry): Promise<void> {
    this.apiCallLogs.unshift(entry);
    if (this.apiCallLogs.length > 10_000) {
      this.apiCallLogs.length = 10_000;
    }
  }

  async listApiCallLogs(
    query: ApiCallLogQuery & { limit: number; offset: number }
  ): Promise<ApiCallLogListResponse> {
    let rows = this.apiCallLogs;
    if (query.userId) rows = rows.filter((r) => r.userId === query.userId);
    if (query.userEmail) {
      const needle = query.userEmail.toLowerCase();
      rows = rows.filter((r) => r.userEmail?.toLowerCase().includes(needle));
    }
    if (query.provider) rows = rows.filter((r) => r.provider === query.provider);
    if (query.operation) rows = rows.filter((r) => r.operation === query.operation);
    if (query.status) rows = rows.filter((r) => r.status === query.status);
    if (query.meetingId) rows = rows.filter((r) => r.meetingId === query.meetingId);
    if (query.fromMs !== undefined) {
      const fromMs = query.fromMs;
      rows = rows.filter((r) => r.createdAt >= fromMs);
    }
    if (query.toMs !== undefined) {
      const toMs = query.toMs;
      rows = rows.filter((r) => r.createdAt < toMs);
    }
    const total = rows.length;
    const entries = rows.slice(query.offset, query.offset + query.limit);
    return { entries, total, limit: query.limit, offset: query.offset };
  }

  async upsertSpeakerCorrection(
    userId: string,
    write: SpeakerCorrectionWrite
  ): Promise<
    | { status: 'applied'; correction: SpeakerCorrection }
    | { status: 'conflict'; server: SpeakerCorrection }
  > {
    const key = `${userId}:${write.id}`;
    const existing = this.speakerCorrections.get(key) ?? null;
    const { baseRevision, ...content } = write;
    const currentRevision = existing?.revision ?? 0;
    if (currentRevision !== baseRevision) {
      // Retry-safety: a re-put whose content already matches the server row is
      // treated as applied (the client's earlier write landed; the ack was lost).
      if (existing && sameCorrectionContent(existing, content)) {
        return { status: 'applied', correction: existing };
      }
      if (existing) return { status: 'conflict', server: existing };
      // baseRevision > 0 against a missing row — client is out of sync.
      // revision 0 signals "no such row on the server" (see contract docs).
      return { status: 'conflict', server: { ...content, revision: 0 } };
    }
    const correction: SpeakerCorrection = { ...content, revision: baseRevision + 1 };
    this.speakerCorrections.set(key, correction);
    return { status: 'applied', correction };
  }

  async listSpeakerCorrections(userId: string, meetingId?: string): Promise<SpeakerCorrection[]> {
    const prefix = `${userId}:`;
    const rows = [...this.speakerCorrections.entries()]
      .filter(([key]) => key.startsWith(prefix))
      .map(([, value]) => value)
      .filter((row) => meetingId === undefined || row.meetingId === meetingId);
    return rows.sort((a, b) => a.correctedAt - b.correctedAt);
  }

  async upsertNamedSpeaker(
    userId: string,
    write: NamedSpeakerWrite
  ): Promise<
    { status: 'applied'; speaker: NamedSpeaker } | { status: 'conflict'; server: NamedSpeaker }
  > {
    const key = `${userId}:${write.id}`;
    const existing = this.namedSpeakers.get(key) ?? null;
    const { baseRevision, ...content } = write;
    const currentRevision = existing?.revision ?? 0;
    if (currentRevision !== baseRevision) {
      // Retry-safety: a re-put matching the server row is applied (lost ack).
      if (existing && sameNamedSpeakerContent(existing, content)) {
        return { status: 'applied', speaker: existing };
      }
      if (existing) return { status: 'conflict', server: existing };
      // baseRevision > 0 against a missing row — client is out of sync.
      return { status: 'conflict', server: { ...content, revision: 0 } };
    }
    const speaker: NamedSpeaker = { ...content, revision: baseRevision + 1 };
    this.namedSpeakers.set(key, speaker);
    return { status: 'applied', speaker };
  }

  async listNamedSpeakers(userId: string): Promise<NamedSpeaker[]> {
    const prefix = `${userId}:`;
    return [...this.namedSpeakers.entries()]
      .filter(([key]) => key.startsWith(prefix))
      .map(([, value]) => value)
      .sort((a, b) => a.createdAt - b.createdAt);
  }

  async upsertTranscriptAnnotation(
    userId: string,
    write: TranscriptAnnotationWrite
  ): Promise<
    | { status: 'applied'; annotation: TranscriptAnnotation }
    | { status: 'conflict'; server: TranscriptAnnotation }
  > {
    const key = `${userId}:${write.id}`;
    const existing = this.transcriptAnnotations.get(key) ?? null;
    const { baseRevision, ...content } = write;
    const currentRevision = existing?.revision ?? 0;
    if (currentRevision !== baseRevision) {
      // Retry-safety: a re-put matching the server row is applied (lost ack).
      if (existing && sameAnnotationContent(existing, content)) {
        return { status: 'applied', annotation: existing };
      }
      if (existing) return { status: 'conflict', server: existing };
      // baseRevision > 0 against a missing row — client is out of sync.
      return { status: 'conflict', server: { ...content, revision: 0 } };
    }
    const annotation: TranscriptAnnotation = { ...content, revision: baseRevision + 1 };
    this.transcriptAnnotations.set(key, annotation);
    return { status: 'applied', annotation };
  }

  async listTranscriptAnnotations(
    userId: string,
    filter: {
      meetingId?: string | undefined;
      kind?: AnnotationKind | undefined;
      openOnly?: boolean | undefined;
    }
  ): Promise<TranscriptAnnotation[]> {
    const prefix = `${userId}:`;
    return [...this.transcriptAnnotations.entries()]
      .filter(([key]) => key.startsWith(prefix))
      .map(([, value]) => value)
      .filter((row) => filter.meetingId === undefined || row.meetingId === filter.meetingId)
      .filter((row) => filter.kind === undefined || row.kind === filter.kind)
      .filter((row) => !filter.openOnly || (row.resolvedAt === null && row.deletedAt === null))
      .sort((a, b) => a.createdAt - b.createdAt);
  }
}

/** Content equality ignoring the server-owned revision. */
function sameAnnotationContent(
  a: Omit<TranscriptAnnotation, 'revision'>,
  b: Omit<TranscriptAnnotation, 'revision'>
): boolean {
  return (
    a.id === b.id &&
    a.meetingId === b.meetingId &&
    a.anchor.segmentId === b.anchor.segmentId &&
    a.anchor.startWord === b.anchor.startWord &&
    a.anchor.endSegmentId === b.anchor.endSegmentId &&
    a.anchor.endWord === b.anchor.endWord &&
    a.kind === b.kind &&
    a.body === b.body &&
    a.assignee === b.assignee &&
    a.dueAt === b.dueAt &&
    a.resolvedAt === b.resolvedAt &&
    a.createdAt === b.createdAt &&
    a.updatedAt === b.updatedAt &&
    a.deletedAt === b.deletedAt &&
    a.deviceId === b.deviceId
  );
}

/** Content equality ignoring the server-owned revision. */
function sameNamedSpeakerContent(
  a: Omit<NamedSpeaker, 'revision'>,
  b: Omit<NamedSpeaker, 'revision'>
): boolean {
  return (
    a.id === b.id &&
    a.displayName === b.displayName &&
    a.embeddingRef === b.embeddingRef &&
    a.createdAt === b.createdAt &&
    a.updatedAt === b.updatedAt &&
    a.deviceId === b.deviceId
  );
}

/** Content equality ignoring the server-owned revision. */
function sameCorrectionContent(
  a: Omit<SpeakerCorrection, 'revision'>,
  b: Omit<SpeakerCorrection, 'revision'>
): boolean {
  return (
    a.id === b.id &&
    a.meetingId === b.meetingId &&
    a.segmentRef === b.segmentRef &&
    a.fromLabel === b.fromLabel &&
    a.toLabel === b.toLabel &&
    a.namedSpeakerId === b.namedSpeakerId &&
    a.correctedAt === b.correctedAt &&
    a.deviceId === b.deviceId
  );
}
