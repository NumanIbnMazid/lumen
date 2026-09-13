import type { GlobalConfigDefaults, UserConfigOverride } from '@lumen/billing-core';

/**
 * A live session with no heartbeat for this long is treated as dead and reaped
 * before the concurrency count is enforced. The desktop heartbeats every ~30 s
 * while a live session is active; this tolerates ~4 missed beats (reconnect
 * backoff, brief network loss) before freeing the slot. Without this, an
 * ungraceful desktop exit (crash, force-quit, dropped network) that never sends
 * `/session/close` would orphan the slot forever and permanently block the
 * account with `concurrency_limit`.
 */
export const STALE_LIVE_SESSION_TTL_MS = 120_000;

/** Result of the atomic concurrency reservation used by token provisioning. */
export type LiveSessionReservation =
  | { state: 'opened'; generation: string }
  | {
      state: 'refreshed';
      /**
       * Opaque lifecycle identity. Null is migration-lagged state and must fail
       * closed rather than minting a grant that cannot be finalized safely.
       */
      generation: string | null;
      /**
       * Server-bound processor for this active session. Null means the first
       * request is still provisioning and no second request may mint a grant.
       */
      vendor: string | null;
    };

/** Raw routing JSON plus the server-owned storage revision used for CAS. */
export interface RoutingPolicySnapshot {
  revision: number;
  policy: unknown | null;
}

export interface RateCardAuditInput {
  actorUserId: string | null;
  action: 'rate_card.create';
  target: string;
  detail: Record<string, unknown>;
}

export interface RoutingPolicyAuditInput {
  actorUserId: string | null;
  action: 'routing_policy.update' | 'routing_policy.repair';
  target: string;
  detail: Record<string, unknown>;
}

export type RoutingPolicyApplyResult =
  | { status: 'applied'; revision: number }
  | { status: 'conflict'; currentRevision: number };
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
  upsertPlanRevision(revision: PlanRevision): Promise<void>;
  /** Removes a revision when no subscription references it. */
  deletePlanRevision(id: string): Promise<{ deleted: boolean; reason?: string }>;

  // App users (admin)
  listAppUsers(): Promise<AppUser[]>;
  getAppUser(userId: string): Promise<AppUser | null>;
  upsertAppUser(user: AppUser): Promise<void>;
  setAppUserStatus(userId: string, status: AppUser['status']): Promise<void>;
  setAppUserByokEnabled(userId: string, enabled: boolean): Promise<void>;

  // Subscriptions / trial
  getSubscriptionByUser(userId: string): Promise<Subscription | null>;
  upsertSubscription(subscription: Subscription): Promise<void>;
  getTrialGrant(userId: string): Promise<TrialGrant | null>;
  getTrialByDeviceFingerprint(fingerprint: string): Promise<TrialGrant | null>;
  upsertTrialGrant(grant: TrialGrant): Promise<void>;
  listSubscriptions(): Promise<Subscription[]>;
  listTrialGrants(): Promise<TrialGrant[]>;

  // Usage
  getUsageRollup(userId: string): Promise<UsageRollup>;
  /**
   * Append usage events idempotently. Returns how many were newly accepted vs
   * ignored as duplicates (matched on (userId, clientEventId)), plus the set of
   * `clientEventId`s now durably stored (accepted OR already-present duplicate)
   * so the client can drop exactly those from its outbox.
   */
  recordUsageEvents(
    userId: string,
    events: readonly UsageEvent[]
  ): Promise<{ accepted: number; duplicates: number; ackedIds: string[] }>;

  getUsageAdjustmentTotals(
    userId: string,
    periodStart: number,
    periodEnd: number
  ): Promise<UsageAdjustmentTotals>;

  recordUsageAdjustment(args: {
    userId: string;
    periodStart: number;
    periodEnd: number;
    direction: UsageAdminAdjustment['direction'];
    minutes: number;
    aiCredits: number;
    actorUserId: string | null;
  }): Promise<UsageAdminAdjustment>;

  listUsageAdjustmentsInRange(fromMs: number, toMs: number): Promise<UsageAdminAdjustment[]>;

  /** Count usage events created strictly before `beforeMs` (retention reporting, LUM-0041). */
  countUsageEventsBefore(beforeMs: number): Promise<number>;

  /** Count API-call log rows created strictly before `beforeMs` (retention reporting, LUM-0041). */
  countApiCallLogsBefore(beforeMs: number): Promise<number>;

  /** Count audit-log rows created strictly before `beforeMs` (retention reporting, LUM-0041). */
  countAuditLogsBefore(beforeMs: number): Promise<number>;

  // Billing ledger (admin finance)
  upsertBillingTransaction(transaction: BillingTransaction): Promise<void>;
  listBillingTransactions(args: {
    fromMs?: number;
    toMs?: number;
    userId?: string;
    status?: BillingTransaction['status'];
    limit?: number;
  }): Promise<BillingTransaction[]>;

  // Concurrency (per-tenant live session caps below vendor limits)
  getActiveSessionCount(userId: string): Promise<number>;
  /** Active session counts for many users in ONE query (LUM-0013). Users with no
   * live session are absent from the map (callers default to 0). */
  getActiveSessionCounts(userIds: string[]): Promise<Map<string, number>>;
  /**
   * Bump the liveness clock of an open session (desktop heartbeat). No-op when
   * the session is unknown/closed. Keeps a long live meeting from being reaped
   * by {@link STALE_LIVE_SESSION_TTL_MS}.
   */
  bumpSession(userId: string, sessionId: string): Promise<void>;
  openSession(userId: string, sessionId: string): Promise<void>;
  closeSession(userId: string, sessionId: string): Promise<void>;
  /**
   * Close only the lifecycle represented by `generation`. Used for request
   * rollback so a stale request cannot close a newer reuse of the session ID.
   */
  closeSessionGeneration(userId: string, sessionId: string, generation: string): Promise<void>;
  /**
   * Atomically reserve a live session slot when the active count is below
   * `concurrencyLimit`. Returns an opened reservation for a new row, the
   * server-bound vendor for an already-open session, and `null` when the limit
   * is hit. A refreshed reservation with a null vendor is still initializing
   * and must not issue another grant.
   */
  tryOpenSession(
    userId: string,
    sessionId: string,
    concurrencyLimit: number
  ): Promise<LiveSessionReservation | null>;
  /**
   * Atomically finalize a grant only while this exact lifecycle is active,
   * binding its first successfully provisioned processor and returning the
   * durable binding. A close/reopen invalidates the generation, and a
   * concurrent caller can never replace a non-null vendor.
   */
  finalizeSessionGrant(
    userId: string,
    sessionId: string,
    generation: string,
    vendor: string
  ): Promise<string | null>;

  // Managed config
  getGlobalConfigDefaults(): Promise<GlobalConfigDefaults>;
  setGlobalConfigDefaults(defaults: GlobalConfigDefaults): Promise<void>;
  // Dashboard-owned vendor routing policy (LUM-0043/LUM-0189). Stored JSON is
  // deliberately unknown until the routing-policy service validates it.
  getRoutingPolicySnapshot(): Promise<RoutingPolicySnapshot>;
  /** Install the boot default only while no policy exists. */
  initializeRoutingPolicy(policy: VendorRoutingPolicy): Promise<boolean>;
  /** Atomically compare version, persist policy, and append its audit row. */
  applyRoutingPolicy(args: {
    expectedRevision: number;
    policy: VendorRoutingPolicy;
    audit: RoutingPolicyAuditInput;
  }): Promise<RoutingPolicyApplyResult>;
  getUserConfigOverride(userId: string): Promise<UserConfigOverride | null>;
  setUserConfigOverride(userId: string, override: UserConfigOverride): Promise<void>;
  clearUserConfigOverride(userId: string): Promise<void>;

  /** Platform-wide usage aggregates in `[sinceMs, untilMs)`. */
  aggregateUsageInRange(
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
  >;

  /** @deprecated Prefer aggregateUsageInRange for bounded vendor ops periods. */
  aggregateUsageSince(sinceMs: number): Promise<
    Array<{
      kind: string;
      eventCount: number;
      billableSeconds: number;
      inTokens: number;
      outTokens: number;
      estCostUsd: number;
    }>
  >;

  // Provider rate cards
  listRateCards(): Promise<ProviderRateCard[]>;
  /** Create only; false when this live provider/SKU already exists. */
  createLiveRateCard(card: ProviderRateCard, audit: RateCardAuditInput): Promise<boolean>;
  updateRateCard(card: ProviderRateCard): Promise<void>;
  deleteRateCard(id: string): Promise<boolean>;

  // Pricing drift inbox
  listPricingAlerts(): Promise<PricingAlert[]>;
  getPricingAlert(id: string): Promise<PricingAlert | null>;
  upsertPricingAlert(alert: PricingAlert): Promise<void>;
  deletePricingAlert(id: string): Promise<boolean>;
  getPricingMonitorStatus(): Promise<PricingMonitorStatus>;
  setPricingMonitorLastRun(
    at: number,
    meta: { cardsChecked: number; driftsDetected: number; referenceSource: string }
  ): Promise<void>;

  // Webhook idempotency
  hasProcessedWebhook(eventId: string): Promise<boolean>;
  /** First-writer claim for webhook processing. False means another worker already claimed it. */
  claimWebhook(eventId: string): Promise<boolean>;
  /** Releases a claim when processing fails before durable side effects complete. */
  releaseWebhookClaim(eventId: string): Promise<void>;
  markWebhookProcessed(eventId: string): Promise<void>;

  // Audit (admin)
  appendAudit(entry: {
    actorUserId: string | null;
    action: string;
    target: string | null;
    detail: Record<string, unknown> | null;
  }): Promise<void>;
  listAuditLog(limit?: number): Promise<AuditLogEntry[]>;

  // Vendor billing snapshots (Phase 2)
  upsertVendorBillingSnapshot(snapshot: VendorBillingSnapshot): Promise<void>;
  listVendorBillingSnapshots(args: {
    periodStart: number;
    periodEnd: number;
  }): Promise<VendorBillingSnapshot[]>;

  // Managed config rollouts (Phase 2)
  upsertConfigRollout(job: ConfigRolloutJob): Promise<void>;
  getConfigRollout(id: string): Promise<ConfigRolloutJob | null>;
  listConfigRollouts(limit?: number): Promise<ConfigRolloutJob[]>;

  // API call observability (LUM-0028)
  appendApiCallLog(entry: ApiCallLogEntry): Promise<void>;
  listApiCallLogs(
    query: ApiCallLogQuery & { limit: number; offset: number }
  ): Promise<ApiCallLogListResponse>;

  // Speaker-correction sync (LUM-0025, paid-path correction leg). OCC lives in
  // the store so the revision check + write is atomic per backend:
  // applied → revision = baseRevision + 1; conflict → current server state.
  // A retry whose content matches the server row is applied idempotently.
  upsertSpeakerCorrection(
    userId: string,
    write: SpeakerCorrectionWrite
  ): Promise<
    | { status: 'applied'; correction: SpeakerCorrection }
    | { status: 'conflict'; server: SpeakerCorrection }
  >;
  listSpeakerCorrections(userId: string, meetingId?: string): Promise<SpeakerCorrection[]>;

  // Named-speaker profile sync (LUM-0025, correction leg). Same per-row OCC
  // contract as speaker corrections: the label graph syncs, embeddings stay local.
  upsertNamedSpeaker(
    userId: string,
    write: NamedSpeakerWrite
  ): Promise<
    { status: 'applied'; speaker: NamedSpeaker } | { status: 'conflict'; server: NamedSpeaker }
  >;
  listNamedSpeakers(userId: string): Promise<NamedSpeaker[]>;

  // Transcript-annotation sync (LUM-0053: comments, highlights, action items).
  // Same per-row OCC contract as speaker corrections: applied → revision =
  // baseRevision + 1; conflict → current server state; content-equal retry is
  // applied idempotently. Deletion is a soft tombstone (deletedAt) so every
  // device observes it through the same OCC channel.
  upsertTranscriptAnnotation(
    userId: string,
    write: TranscriptAnnotationWrite
  ): Promise<
    | { status: 'applied'; annotation: TranscriptAnnotation }
    | { status: 'conflict'; server: TranscriptAnnotation }
  >;
  listTranscriptAnnotations(
    userId: string,
    filter: {
      meetingId?: string | undefined;
      kind?: AnnotationKind | undefined;
      openOnly?: boolean | undefined;
    }
  ): Promise<TranscriptAnnotation[]>;
}
