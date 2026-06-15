import {
  DEFAULT_PLAN_REVISIONS,
  type GlobalConfigDefaults,
  SEED_RATE_CARDS,
  type UserConfigOverride,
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
import pg from 'pg';
import { parsePostgresPoolConfig } from './connection-url.js';
import type { ControlPlaneStore } from './port.js';

const { Pool } = pg;

type MonitorMeta = {
  cardsChecked: number;
  driftsDetected: number;
  referenceSource: string;
  lastRunAt: number | null;
  intervalMs: number;
};

function rowToPlan(r: pg.QueryResultRow): PlanRevision {
  return {
    id: r.id,
    planSlug: r.plan_slug,
    version: r.version,
    displayName: r.display_name,
    priceUsd: Number(r.price_usd),
    billingInterval: r.billing_interval,
    includedMinutes: r.included_minutes,
    aiCredits: r.ai_credits,
    overageUsdPerHour: Number(r.overage_usd_per_hour),
    concurrencyLimit: r.concurrency_limit,
    features: r.features,
    technical: r.technical,
    effectiveFrom: new Date(r.effective_from).getTime(),
    isPublic: r.is_public,
    paddlePriceId: r.paddle_price_id ?? null,
  };
}

function rowToSub(r: pg.QueryResultRow): Subscription {
  return {
    id: r.id,
    userId: r.user_id,
    orgId: r.org_id,
    paddleSubscriptionId: r.paddle_subscription_id,
    status: r.status,
    planRevisionId: r.plan_revision_id,
    currentPeriodEnd: new Date(r.current_period_end).getTime(),
    createdAt: new Date(r.created_at).getTime(),
    canceledAt: r.canceled_at ? new Date(r.canceled_at).getTime() : null,
  };
}

function rowToRateCard(r: pg.QueryResultRow): ProviderRateCard {
  return {
    id: r.id,
    provider: r.provider,
    sku: r.sku,
    unit: r.unit,
    unitCostUsd: Number(r.unit_cost_usd),
    effectiveFrom: new Date(r.effective_from).getTime(),
    source: r.source,
    verifiedAt: new Date(r.verified_at).getTime(),
  };
}

function rowToAlert(r: pg.QueryResultRow): PricingAlert {
  return {
    id: r.id,
    provider: r.provider,
    sku: r.sku,
    unit: r.unit ?? 'hour',
    previousUnitCostUsd: Number(r.previous_unit_cost_usd),
    observedUnitCostUsd: Number(r.observed_unit_cost_usd),
    deltaFraction: Number(r.delta_fraction),
    status: r.status,
    detectedAt: new Date(r.detected_at).getTime(),
    referenceSource: r.reference_source ?? undefined,
  };
}

/** Postgres-backed control plane store (service role connection). */
export class PostgresStore implements ControlPlaneStore {
  private monitor: MonitorMeta = {
    cardsChecked: 0,
    driftsDetected: 0,
    referenceSource: 'catalog',
    lastRunAt: null,
    intervalMs: 86_400_000,
  };

  constructor(private readonly pool: pg.Pool) {}

  static async connect(databaseUrl: string): Promise<PostgresStore> {
    const pool = new Pool({ ...parsePostgresPoolConfig(databaseUrl), max: 10 });
    const store = new PostgresStore(pool);
    await store.ensureSchemaPatches();
    await store.ensureSeeded();
    await store.loadMonitorMeta();
    return store;
  }

  /** Idempotent DDL for databases created before newer migrations were applied. */
  private async ensureSchemaPatches(): Promise<void> {
    await this.pool.query(`
      alter table public.pricing_plan_revision
        add column if not exists paddle_price_id text
    `);
  }

  private async ensureSeeded(): Promise<void> {
    const { rows } = await this.pool.query('select count(*)::int as n from pricing_plan_revision');
    if (rows[0]?.n > 0) return;
    for (const rev of DEFAULT_PLAN_REVISIONS) {
      await this.pool.query(
        'insert into pricing_plan (slug, name, is_public) values ($1,$2,$3) on conflict do nothing',
        [rev.planSlug, rev.displayName, rev.isPublic]
      );
      await this.upsertPlanRevision(rev);
    }
    for (const card of SEED_RATE_CARDS) {
      await this.pool.query(
        `insert into provider_rate_card (id, provider, sku, unit, unit_cost_usd, effective_from, source, verified_at)
         values ($1,$2,$3,$4,$5,to_timestamp($6/1000.0),$7,to_timestamp($8/1000.0))
         on conflict (id) do nothing`,
        [
          card.id,
          card.provider,
          card.sku,
          card.unit,
          card.unitCostUsd,
          card.effectiveFrom,
          card.source,
          card.verifiedAt,
        ]
      );
    }
  }

  private async loadMonitorMeta(): Promise<void> {
    const { rows } = await this.pool.query('select pricing_monitor from app_config where id = 1');
    const raw = rows[0]?.pricing_monitor as Partial<MonitorMeta> | undefined;
    if (raw) this.monitor = { ...this.monitor, ...raw };
  }

  private async saveMonitorMeta(): Promise<void> {
    await this.pool.query(
      `insert into app_config (id, pricing_monitor) values (1, $1::jsonb)
       on conflict (id) do update set pricing_monitor = excluded.pricing_monitor, updated_at = now()`,
      [JSON.stringify(this.monitor)]
    );
  }

  async listPlanRevisions(): Promise<PlanRevision[]> {
    const { rows } = await this.pool.query(
      'select * from pricing_plan_revision order by plan_slug, version'
    );
    return rows.map(rowToPlan);
  }

  async getPlanRevision(id: string): Promise<PlanRevision | null> {
    const { rows } = await this.pool.query('select * from pricing_plan_revision where id = $1', [
      id,
    ]);
    return rows[0] ? rowToPlan(rows[0]) : null;
  }

  async upsertPlanRevision(revision: PlanRevision): Promise<void> {
    await this.pool.query(
      `insert into pricing_plan (slug, name, is_public) values ($1,$2,$3)
       on conflict (slug) do update set
         name = excluded.name,
         is_public = excluded.is_public`,
      [revision.planSlug, revision.displayName, revision.isPublic]
    );
    await this.pool.query(
      `insert into pricing_plan_revision (
        id, plan_slug, version, display_name, price_usd, billing_interval,
        included_minutes, ai_credits, overage_usd_per_hour, concurrency_limit,
        features, technical, effective_from, is_public, paddle_price_id
      ) values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11::jsonb,$12::jsonb,to_timestamp($13/1000.0),$14,$15)
      on conflict (id) do update set
        display_name = excluded.display_name,
        price_usd = excluded.price_usd,
        included_minutes = excluded.included_minutes,
        ai_credits = excluded.ai_credits,
        overage_usd_per_hour = excluded.overage_usd_per_hour,
        concurrency_limit = excluded.concurrency_limit,
        features = excluded.features,
        technical = excluded.technical,
        effective_from = excluded.effective_from,
        is_public = excluded.is_public,
        paddle_price_id = excluded.paddle_price_id`,
      [
        revision.id,
        revision.planSlug,
        revision.version,
        revision.displayName,
        revision.priceUsd,
        revision.billingInterval,
        revision.includedMinutes,
        revision.aiCredits,
        revision.overageUsdPerHour,
        revision.concurrencyLimit,
        JSON.stringify(revision.features),
        JSON.stringify(revision.technical),
        revision.effectiveFrom,
        revision.isPublic,
        revision.paddlePriceId,
      ]
    );
  }

  async deletePlanRevision(id: string): Promise<{ deleted: boolean; reason?: string }> {
    const { rows } = await this.pool.query(
      'select count(*)::int as n from subscription where plan_revision_id = $1',
      [id]
    );
    if ((rows[0]?.n ?? 0) > 0) return { deleted: false, reason: 'in_use_by_subscriptions' };
    const res = await this.pool.query('delete from pricing_plan_revision where id = $1', [id]);
    if ((res.rowCount ?? 0) === 0) return { deleted: false, reason: 'not_found' };
    return { deleted: true };
  }

  async listAppUsers(): Promise<AppUser[]> {
    const { rows } = await this.pool.query('select * from app_user order by created_at desc');
    return rows.map((r) => ({
      id: r.id,
      email: r.email,
      status: r.status,
      createdAt: new Date(r.created_at).getTime(),
    }));
  }

  async getAppUser(userId: string): Promise<AppUser | null> {
    const { rows } = await this.pool.query('select * from app_user where id = $1', [userId]);
    if (!rows[0]) return null;
    const r = rows[0];
    return {
      id: r.id,
      email: r.email,
      status: r.status,
      createdAt: new Date(r.created_at).getTime(),
    };
  }

  async upsertAppUser(user: AppUser): Promise<void> {
    await this.pool.query(
      `insert into app_user (id, email, status, created_at)
       values ($1,$2,$3,to_timestamp($4/1000.0))
       on conflict (id) do update set email = excluded.email, status = excluded.status`,
      [user.id, user.email, user.status, user.createdAt]
    );
  }

  async setAppUserStatus(userId: string, status: AppUser['status']): Promise<void> {
    await this.pool.query('update app_user set status = $2 where id = $1', [userId, status]);
  }

  async getSubscriptionByUser(userId: string): Promise<Subscription | null> {
    const { rows } = await this.pool.query(
      'select * from subscription where user_id = $1 order by created_at desc limit 1',
      [userId]
    );
    return rows[0] ? rowToSub(rows[0]) : null;
  }

  async upsertSubscription(subscription: Subscription): Promise<void> {
    await this.pool.query(
      `insert into subscription (
        id, user_id, org_id, paddle_subscription_id, status, plan_revision_id,
        current_period_end, created_at, canceled_at
      ) values ($1,$2,$3,$4,$5,$6,to_timestamp($7/1000.0),to_timestamp($8/1000.0),$9)
      on conflict (id) do update set
        status = excluded.status,
        plan_revision_id = excluded.plan_revision_id,
        current_period_end = excluded.current_period_end,
        canceled_at = excluded.canceled_at`,
      [
        subscription.id,
        subscription.userId,
        subscription.orgId,
        subscription.paddleSubscriptionId,
        subscription.status,
        subscription.planRevisionId,
        subscription.currentPeriodEnd,
        subscription.createdAt,
        subscription.canceledAt ? new Date(subscription.canceledAt) : null,
      ]
    );
  }

  async getTrialGrant(userId: string): Promise<TrialGrant | null> {
    const { rows } = await this.pool.query('select * from trial_grant where user_id = $1', [
      userId,
    ]);
    if (!rows[0]) return null;
    const r = rows[0];
    return {
      id: r.id,
      userId: r.user_id,
      minutes: r.minutes,
      aiCredits: r.ai_credits,
      deviceFingerprint: r.device_fingerprint,
      claimedAt: new Date(r.claimed_at).getTime(),
    };
  }

  async getTrialByDeviceFingerprint(fingerprint: string): Promise<TrialGrant | null> {
    const { rows } = await this.pool.query(
      'select * from trial_grant where device_fingerprint = $1',
      [fingerprint]
    );
    if (!rows[0]) return null;
    const r = rows[0];
    return {
      id: r.id,
      userId: r.user_id,
      minutes: r.minutes,
      aiCredits: r.ai_credits,
      deviceFingerprint: r.device_fingerprint,
      claimedAt: new Date(r.claimed_at).getTime(),
    };
  }

  async upsertTrialGrant(grant: TrialGrant): Promise<void> {
    await this.pool.query(
      `insert into trial_grant (id, user_id, minutes, ai_credits, device_fingerprint, claimed_at)
       values ($1,$2,$3,$4,$5,to_timestamp($6/1000.0))
       on conflict (user_id) do nothing`,
      [
        grant.id,
        grant.userId,
        grant.minutes,
        grant.aiCredits,
        grant.deviceFingerprint,
        grant.claimedAt,
      ]
    );
  }

  async listSubscriptions(): Promise<Subscription[]> {
    const { rows } = await this.pool.query('select * from subscription order by created_at desc');
    return rows.map(rowToSub);
  }

  async listTrialGrants(): Promise<TrialGrant[]> {
    const { rows } = await this.pool.query('select * from trial_grant order by claimed_at desc');
    return rows.map((r) => ({
      id: r.id,
      userId: r.user_id,
      minutes: r.minutes,
      aiCredits: r.ai_credits,
      deviceFingerprint: r.device_fingerprint,
      claimedAt: new Date(r.claimed_at).getTime(),
    }));
  }

  async getUsageRollup(userId: string): Promise<UsageRollup> {
    const { rows } = await this.pool.query(
      'select * from usage_rollup where user_id = $1 order by period_start desc limit 1',
      [userId]
    );
    if (rows[0]) {
      const r = rows[0];
      return {
        userId,
        periodStart: new Date(r.period_start).getTime(),
        periodEnd: new Date(r.period_end).getTime(),
        minutesUsed: r.minutes_used,
        aiCreditsUsed: r.ai_credits_used,
      };
    }
    return {
      userId,
      periodStart: 0,
      periodEnd: Number.MAX_SAFE_INTEGER,
      minutesUsed: 0,
      aiCreditsUsed: 0,
    };
  }

  async recordUsageEvents(
    userId: string,
    events: readonly UsageEvent[]
  ): Promise<{ accepted: number; duplicates: number }> {
    let accepted = 0;
    let duplicates = 0;
    for (const e of events) {
      const res = await this.pool.query(
        `insert into usage_event (
          user_id, client_event_id, kind, meeting_id, billable_seconds,
          in_tokens, out_tokens, est_cost_usd, created_at
        ) values ($1,$2,$3,$4,$5,$6,$7,$8,to_timestamp($9/1000.0))
        on conflict (user_id, client_event_id) do nothing
        returning id`,
        [
          userId,
          e.clientEventId,
          e.kind,
          e.meetingId,
          e.billableSeconds ?? null,
          e.inTokens ?? null,
          e.outTokens ?? null,
          e.estCostUsd,
          e.createdAt,
        ]
      );
      if (res.rowCount === 0) duplicates += 1;
      else accepted += 1;
    }
    return { accepted, duplicates };
  }

  async getActiveSessionCount(_userId: string): Promise<number> {
    return 0;
  }
  async openSession(_userId: string, _sessionId: string): Promise<void> {}
  async closeSession(_userId: string, _sessionId: string): Promise<void> {}

  async getGlobalConfigDefaults(): Promise<GlobalConfigDefaults> {
    const { rows } = await this.pool.query('select * from app_config where id = 1');
    const r = rows[0];
    if (!r) return {};
    return {
      recapModel: r.recap_model ?? undefined,
      chatModel: r.chat_model ?? undefined,
      maxSpeakers: r.max_speakers ?? undefined,
      speakerThreshold: r.speaker_threshold ? Number(r.speaker_threshold) : undefined,
    };
  }

  async setGlobalConfigDefaults(defaults: GlobalConfigDefaults): Promise<void> {
    await this.pool.query(
      `insert into app_config (id, recap_model, chat_model, max_speakers, speaker_threshold, updated_at)
       values (1,$1,$2,$3,$4,now())
       on conflict (id) do update set
         recap_model = excluded.recap_model,
         chat_model = excluded.chat_model,
         max_speakers = excluded.max_speakers,
         speaker_threshold = excluded.speaker_threshold,
         updated_at = now()`,
      [
        defaults.recapModel ?? null,
        defaults.chatModel ?? null,
        defaults.maxSpeakers ?? null,
        defaults.speakerThreshold ?? null,
      ]
    );
  }

  async getUserConfigOverride(userId: string): Promise<UserConfigOverride | null> {
    const { rows } = await this.pool.query(
      'select override from app_config_override where user_id = $1',
      [userId]
    );
    return rows[0]?.override ?? null;
  }

  async setUserConfigOverride(userId: string, override: UserConfigOverride): Promise<void> {
    await this.pool.query(
      `insert into app_config_override (user_id, override, updated_at)
       values ($1,$2::jsonb,now())
       on conflict (user_id) do update set override = excluded.override, updated_at = now()`,
      [userId, JSON.stringify(override)]
    );
  }

  async listRateCards(): Promise<ProviderRateCard[]> {
    const { rows } = await this.pool.query(
      'select * from provider_rate_card order by provider, sku'
    );
    return rows.map(rowToRateCard);
  }

  async updateRateCard(card: ProviderRateCard): Promise<void> {
    await this.pool.query(
      `update provider_rate_card set unit_cost_usd = $2, source = $3, verified_at = to_timestamp($4/1000.0)
       where id = $1`,
      [card.id, card.unitCostUsd, card.source, card.verifiedAt]
    );
  }

  async deleteRateCard(id: string): Promise<boolean> {
    const res = await this.pool.query('delete from provider_rate_card where id = $1', [id]);
    return (res.rowCount ?? 0) > 0;
  }

  async listPricingAlerts(): Promise<PricingAlert[]> {
    const { rows } = await this.pool.query('select * from pricing_alert order by detected_at desc');
    return rows.map(rowToAlert);
  }

  async getPricingAlert(id: string): Promise<PricingAlert | null> {
    const { rows } = await this.pool.query('select * from pricing_alert where id = $1', [id]);
    return rows[0] ? rowToAlert(rows[0]) : null;
  }

  async upsertPricingAlert(alert: PricingAlert): Promise<void> {
    await this.pool.query(
      `insert into pricing_alert (
        id, provider, sku, unit, previous_unit_cost_usd, observed_unit_cost_usd,
        delta_fraction, status, detected_at, reference_source
      ) values ($1,$2,$3,$4,$5,$6,$7,$8,to_timestamp($9/1000.0),$10)
      on conflict (id) do update set status = excluded.status`,
      [
        alert.id,
        alert.provider,
        alert.sku,
        alert.unit,
        alert.previousUnitCostUsd,
        alert.observedUnitCostUsd,
        alert.deltaFraction,
        alert.status,
        alert.detectedAt,
        alert.referenceSource ?? null,
      ]
    );
  }

  async deletePricingAlert(id: string): Promise<boolean> {
    const res = await this.pool.query('delete from pricing_alert where id = $1', [id]);
    return (res.rowCount ?? 0) > 0;
  }

  async getPricingMonitorStatus(): Promise<PricingMonitorStatus> {
    const pending = (await this.listPricingAlerts()).filter((a) => a.status === 'pending').length;
    return {
      lastRunAt: this.monitor.lastRunAt,
      intervalMs: this.monitor.intervalMs,
      referenceSource: this.monitor.referenceSource,
      cardsChecked: this.monitor.cardsChecked,
      pendingAlertCount: pending,
      driftsDetectedLastRun: this.monitor.driftsDetected,
    };
  }

  async setPricingMonitorLastRun(
    at: number,
    meta: { cardsChecked: number; driftsDetected: number; referenceSource: string }
  ): Promise<void> {
    this.monitor = { ...this.monitor, ...meta, lastRunAt: at };
    await this.saveMonitorMeta();
  }

  async hasProcessedWebhook(eventId: string): Promise<boolean> {
    const { rows } = await this.pool.query('select 1 from webhook_event where event_id = $1', [
      eventId,
    ]);
    return rows.length > 0;
  }

  async markWebhookProcessed(eventId: string): Promise<void> {
    await this.pool.query(
      'insert into webhook_event (event_id) values ($1) on conflict do nothing',
      [eventId]
    );
  }

  async appendAudit(entry: {
    actorUserId: string | null;
    action: string;
    target: string | null;
    detail: Record<string, unknown> | null;
  }): Promise<void> {
    await this.pool.query(
      'insert into audit_log (actor_user_id, action, target, detail) values ($1,$2,$3,$4::jsonb)',
      [entry.actorUserId, entry.action, entry.target, JSON.stringify(entry.detail ?? {})]
    );
  }

  async listAuditLog(limit = 100): Promise<AuditLogEntry[]> {
    const { rows } = await this.pool.query('select * from audit_log order by id desc limit $1', [
      limit,
    ]);
    return rows.map((r) => ({
      id: Number(r.id),
      actorUserId: r.actor_user_id,
      action: r.action,
      target: r.target,
      detail: r.detail,
      createdAt: new Date(r.created_at).getTime(),
    }));
  }
}
