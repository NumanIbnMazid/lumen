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
import pg from 'pg';
import { emptyRollup, resolveUsagePeriod, usageDeltasFromEvent } from '../services/usage-rollup.js';
import { parsePostgresPoolConfig } from './connection-url.js';
import {
  type ControlPlaneStore,
  type LiveSessionReservation,
  type RateCardAuditInput,
  type RoutingPolicyApplyResult,
  type RoutingPolicySnapshot,
  STALE_LIVE_SESSION_TTL_MS,
} from './port.js';
import { isPersistableUserId } from './user-id.js';

const { Pool } = pg;

type MonitorMeta = {
  cardsChecked: number;
  driftsDetected: number;
  referenceSource: string;
  lastRunAt: number | null;
  intervalMs: number;
};

type CatalogSeedPool = Pick<pg.Pool, 'query' | 'connect'>;

async function insertMissingRateCard(
  pool: CatalogSeedPool,
  card: ProviderRateCard,
  audit?: RateCardAuditInput
): Promise<boolean> {
  const client = await pool.connect();
  try {
    await client.query('begin');
    const live = card.unit === 'hour' && (card.sku === 'rt_standard' || card.sku === 'rt_enhanced');
    // Live creation shares a provider/SKU lock with seeds. Other default cards
    // retain their fixed-ID keys: input/output token rates can share a SKU.
    await client.query('select pg_advisory_xact_lock(hashtextextended($1, 0))', [
      live
        ? `live_rate_card:${JSON.stringify([card.provider, card.sku])}`
        : `seed_rate_card:${card.id}`,
    ]);
    const existing = live
      ? await client.query('select id from provider_rate_card where provider=$1 and sku=$2', [
          card.provider,
          card.sku,
        ])
      : await client.query('select id from provider_rate_card where id=$1', [card.id]);
    if (existing.rows.length > 0) {
      await client.query('commit');
      return false;
    }
    const inserted = await client.query(
      `insert into provider_rate_card (id,provider,sku,unit,unit_cost_usd,effective_from,source,verified_at)
       values ($1,$2,$3,$4,$5,to_timestamp($6/1000.0),$7,to_timestamp($8/1000.0))
       on conflict (id) do nothing returning id`,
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
    if (inserted.rows.length > 0 && audit) {
      await client.query(
        'insert into audit_log (actor_user_id, action, target, detail) values ($1,$2,$3,$4::jsonb)',
        [audit.actorUserId, audit.action, audit.target, JSON.stringify(audit.detail)]
      );
    }
    await client.query('commit');
    return inserted.rows.length > 0;
  } catch (error) {
    await client.query('rollback').catch(() => {});
    throw error;
  } finally {
    client.release();
  }
}

/**
 * Seed cards independently from plans. New vendors can add a required card
 * after a production database already has plan revisions, so card inserts must
 * remain idempotent but run on every connection.
 */
export async function seedDefaultCatalog(
  pool: CatalogSeedPool,
  seedPlans: () => Promise<void>
): Promise<void> {
  const { rows } = await pool.query('select count(*)::int as n from pricing_plan_revision');
  if ((rows[0]?.n ?? 0) === 0) await seedPlans();

  for (const card of SEED_RATE_CARDS) {
    await insertMissingRateCard(pool, card);
  }
}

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
    paddleCustomerId: r.paddle_customer_id ?? null,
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

function rowToUsageAdjustment(r: pg.QueryResultRow): UsageAdminAdjustment {
  return {
    id: String(r.id),
    userId: r.user_id,
    periodStart: new Date(r.period_start).getTime(),
    periodEnd: new Date(r.period_end).getTime(),
    direction: r.direction,
    minutes: r.minutes,
    aiCredits: r.ai_credits,
    actorUserId: r.actor_user_id,
    createdAt: new Date(r.created_at).getTime(),
  };
}

function rowToBillingTransaction(r: pg.QueryResultRow): BillingTransaction {
  return {
    id: String(r.id),
    paddleTransactionId: r.paddle_transaction_id ?? null,
    userId: r.user_id ?? null,
    paddleCustomerId: r.paddle_customer_id ?? null,
    paddleSubscriptionId: r.paddle_subscription_id ?? null,
    kind: r.kind,
    status: r.status,
    planRevisionId: r.plan_revision_id ?? null,
    planSlug: r.plan_slug ?? null,
    planDisplayName: r.plan_display_name ?? null,
    billingInterval: r.billing_interval ?? null,
    grossAmountUsd: Number(r.gross_amount_usd),
    feeAmountUsd: Number(r.fee_amount_usd),
    netAmountUsd: Number(r.net_amount_usd),
    discountUsd: Number(r.discount_usd),
    currency: r.currency,
    paymentGateway: r.payment_gateway,
    paymentMethodType: r.payment_method_type ?? null,
    description: r.description ?? null,
    paddleEventId: r.paddle_event_id ?? null,
    occurredAt: new Date(r.occurred_at).getTime(),
    createdAt: new Date(r.created_at).getTime(),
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
    // pg emits idle-client failures on the pool itself. Without a listener,
    // transient network interruptions become an unhandled EventEmitter error
    // and terminate the API process while desktop sessions are recording.
    pool.on('error', (error) => {
      const code = 'code' in error && typeof error.code === 'string' ? error.code : 'unknown';
      console.error('[lumen-api] postgres idle client error', {
        code,
        message: error.message,
      });
    });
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
    await this.pool.query(`
      alter table public.subscription
        add column if not exists paddle_customer_id text
    `);
    await this.pool.query(`
      create table if not exists public.billing_transaction (
        id uuid primary key default gen_random_uuid(),
        paddle_transaction_id text unique,
        user_id uuid references public.app_user (id) on delete set null,
        paddle_customer_id text,
        paddle_subscription_id text,
        kind text not null check (kind in ('subscription_payment', 'one_time', 'refund')),
        status text not null check (status in ('completed', 'refunded', 'failed', 'pending')),
        plan_revision_id text,
        plan_slug text,
        plan_display_name text,
        billing_interval text check (billing_interval in ('month', 'year')),
        gross_amount_usd numeric(12, 4) not null default 0,
        fee_amount_usd numeric(12, 4) not null default 0,
        net_amount_usd numeric(12, 4) not null default 0,
        discount_usd numeric(12, 4) not null default 0,
        currency text not null default 'USD',
        payment_gateway text not null default 'paddle',
        payment_method_type text,
        description text,
        paddle_event_id text,
        occurred_at timestamptz not null,
        created_at timestamptz not null default now()
      )
    `);
    await this.pool.query(`
      create index if not exists billing_transaction_occurred_idx
        on public.billing_transaction (occurred_at desc)
    `);
    await this.pool.query(`
      create table if not exists public.live_session (
        user_id uuid not null references public.app_user (id) on delete cascade,
        session_id text not null,
        opened_at timestamptz not null default now(),
        closed_at timestamptz,
        primary key (user_id, session_id)
      )
    `);
    await this.pool.query(`
      create index if not exists live_session_active_user_idx
        on public.live_session (user_id, opened_at desc)
        where closed_at is null
    `);
    // Liveness heartbeat (added later): a session with no recent heartbeat is
    // reaped before the concurrency count is enforced, so an ungraceful desktop
    // exit can't orphan the slot forever. Backfill existing rows to opened_at
    // so any currently-orphaned session becomes immediately stale (self-heals
    // accounts stuck on concurrency_limit on the first deploy).
    await this.pool.query(`
      alter table public.live_session
        add column if not exists last_seen_at timestamptz
    `);
    await this.pool.query(`
      alter table public.live_session
        add column if not exists vendor_id text,
        add column if not exists generation_id uuid
    `);
    await this.pool.query(`
      update public.live_session
        set last_seen_at = coalesce(last_seen_at, opened_at)
        where last_seen_at is null
    `);
    await this.pool.query(`
      alter table public.app_config
        add column if not exists post_meeting_batch_enabled boolean
    `);
    // These settings were originally introduced only through Supabase migration
    // files. A locally-running API can legitimately point at an older control
    // plane, though; without defensive patches, opening the new dashboard then
    // saving any global config 500s because the INSERT names a missing column.
    // Keep this bootstrap additive so a migration-lagged local/staging database
    // self-heals on API start just like the newer config columns below.
    await this.pool.query(`
      alter table public.app_config
        add column if not exists acoustic_match_threshold numeric(4, 2)
    `);
    await this.pool.query(`
      alter table public.app_config
        add column if not exists speaker_identity_source text
    `);
    await this.pool.query(`
      alter table public.app_config
        add column if not exists routing_policy jsonb
    `);
    // Backfill the embedded legacy version only when the revision column is
    // genuinely introduced. Re-running startup patches must never reconcile a
    // later out-of-band JSON edit into the server-owned CAS revision.
    await this.pool.query(`
      do $$
      begin
        perform pg_advisory_xact_lock(hashtext('lumen.app_config.routing_policy_version')::bigint);
        if not exists (
          select 1
          from information_schema.columns
          where table_schema = 'public'
            and table_name = 'app_config'
            and column_name = 'routing_policy_version'
        ) then
          alter table public.app_config
            add column routing_policy_version bigint not null default 0;

          update public.app_config
            set routing_policy_version = case
              when jsonb_typeof(routing_policy -> 'version') = 'number'
                and (routing_policy ->> 'version')::numeric
                  = trunc((routing_policy ->> 'version')::numeric)
                and (routing_policy ->> 'version')::numeric
                  between 0 and 9007199254740991
              then (routing_policy ->> 'version')::bigint
              else 0
            end
            where routing_policy is not null;
        end if;
      end
      $$;
    `);
    await this.pool.query(`
      update public.app_config
        set routing_policy_version = 0
        where routing_policy_version < 0
           or routing_policy_version > 9007199254740991
    `);
    await this.pool.query(`
      do $$
      begin
        perform pg_advisory_xact_lock(
          hashtext('lumen.app_config.routing_policy_version_range')::bigint
        );
        if not exists (
          select 1
          from pg_constraint
          where conname = 'app_config_routing_policy_version_range'
            and conrelid = 'public.app_config'::regclass
        ) then
          alter table public.app_config
            add constraint app_config_routing_policy_version_range
            check (routing_policy_version between 0 and 9007199254740991);
        end if;
      end
      $$;
    `);
    await this.pool.query(`
      alter table public.app_config
        add column if not exists local_context_advance_ms integer
    `);
    await this.pool.query(`
      alter table public.app_config
        add column if not exists soniox_endpointing jsonb
    `);
    await this.pool.query(`
      alter table public.app_user
        add column if not exists byok_enabled boolean not null default false
    `);
    // usage_event columns the read path selects BY NAME (aggregateUsageFromEvents,
    // the revenue / top-cost queries). A DB created before these were added throws
    // `column "in_tokens" does not exist` from those SELECTs — which 500'd
    // /admin/users for the whole page (LUM-0099). Idempotent + nullable (no backfill,
    // no default): a strict no-op when already present, so it can't harm a current DB.
    // One column per statement, mirroring the proven `app_user`/`app_config` patches above.
    await this.pool.query(
      'alter table public.usage_event add column if not exists billable_seconds integer'
    );
    await this.pool.query(
      'alter table public.usage_event add column if not exists in_tokens integer'
    );
    await this.pool.query(
      'alter table public.usage_event add column if not exists out_tokens integer'
    );
    await this.pool.query(
      'alter table public.usage_event add column if not exists est_cost_usd numeric'
    );
    await this.pool.query('alter table public.usage_event add column if not exists metadata jsonb');
    // Drop the stale provider CHECK (in ('speechmatics','assemblyai')). The
    // vendor registry now routes to soniox/elevenlabs/etc, and the provider
    // value is app-controlled from that registry — a hardcoded CHECK just
    // rejected valid rows and 500'd live sessions once soniox was routable.
    await this.pool.query(`
      alter table public.api_call_log drop constraint if exists api_call_log_provider_check;
      alter table public.provider_rate_card drop constraint if exists provider_rate_card_provider_check;
      alter table public.vendor_billing_snapshot drop constraint if exists vendor_billing_snapshot_provider_check;
    `);
    await this.pool.query(`
      create table if not exists public.speaker_correction (
        user_id uuid not null references public.app_user (id) on delete cascade,
        id text not null,
        meeting_id text not null,
        segment_ref text not null,
        from_label text not null,
        to_label text not null,
        named_speaker_id text,
        corrected_at timestamptz not null,
        device_id text not null,
        revision integer not null check (revision >= 1),
        updated_at timestamptz not null default now(),
        primary key (user_id, id)
      )
    `);
    await this.pool.query(`
      create index if not exists speaker_correction_meeting_idx
        on public.speaker_correction (user_id, meeting_id)
    `);
    await this.pool.query(`
      create table if not exists public.named_speaker (
        user_id uuid not null references public.app_user (id) on delete cascade,
        id text not null,
        display_name text not null,
        embedding_ref text,
        created_at timestamptz not null,
        updated_at timestamptz not null,
        device_id text not null,
        revision integer not null check (revision >= 1),
        synced_at timestamptz not null default now(),
        primary key (user_id, id)
      )
    `);
    await this.pool.query(`
      create table if not exists public.transcript_annotation (
        user_id uuid not null references public.app_user (id) on delete cascade,
        id text not null,
        meeting_id text not null,
        anchor_segment_id text not null,
        anchor_start_word integer not null check (anchor_start_word >= 0),
        anchor_end_segment_id text not null,
        anchor_end_word integer not null check (anchor_end_word >= 0),
        kind text not null check (kind in ('comment','highlight','action')),
        body text not null,
        assignee text,
        due_at timestamptz,
        resolved_at timestamptz,
        created_at timestamptz not null,
        updated_at timestamptz not null,
        deleted_at timestamptz,
        device_id text not null,
        revision integer not null check (revision >= 1),
        synced_at timestamptz not null default now(),
        primary key (user_id, id)
      )
    `);
    await this.pool.query(`
      create index if not exists transcript_annotation_meeting_idx
        on public.transcript_annotation (user_id, meeting_id)
    `);
    await this.pool.query(`
      create index if not exists transcript_annotation_open_action_idx
        on public.transcript_annotation (user_id, kind)
        where resolved_at is null and deleted_at is null
    `);
    await this.pool.query('alter table public.live_session enable row level security');
    await this.pool.query('alter table public.app_config enable row level security');
    await this.pool.query('drop policy if exists live_session_admin_read on public.live_session');
    await this.pool.query(`
      create policy live_session_admin_read on public.live_session
        for select using (public.is_admin())
    `);
    await this.pool.query('drop policy if exists app_config_admin_read on public.app_config');
    await this.pool.query(`
      create policy app_config_admin_read on public.app_config
        for select using (public.is_admin())
    `);
  }

  private async ensureSeeded(): Promise<void> {
    await seedDefaultCatalog(this.pool, async () => {
      for (const rev of DEFAULT_PLAN_REVISIONS) {
        await this.pool.query(
          'insert into pricing_plan (slug, name, is_public) values ($1,$2,$3) on conflict do nothing',
          [rev.planSlug, rev.displayName, rev.isPublic]
        );
        await this.upsertPlanRevision(rev);
      }
    });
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
      byokEnabled: Boolean(r.byok_enabled),
    }));
  }

  async getAppUser(userId: string): Promise<AppUser | null> {
    if (!isPersistableUserId(userId)) return null;
    const { rows } = await this.pool.query('select * from app_user where id = $1', [userId]);
    if (!rows[0]) return null;
    const r = rows[0];
    return {
      id: r.id,
      email: r.email,
      status: r.status,
      createdAt: new Date(r.created_at).getTime(),
      byokEnabled: Boolean(r.byok_enabled),
    };
  }

  async upsertAppUser(user: AppUser): Promise<void> {
    if (!isPersistableUserId(user.id)) return;
    // Deliberately does NOT write byok_enabled: it defaults false at the column
    // and is only ever set by the admin toggle. Keeping it out of the hot
    // auth-path insert means a DB that hasn't run the byok migration yet still
    // provisions users (and serves /session/token) instead of 500-ing.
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

  async setAppUserByokEnabled(userId: string, enabled: boolean): Promise<void> {
    await this.pool.query('update app_user set byok_enabled = $2 where id = $1', [userId, enabled]);
  }

  async getSubscriptionByUser(userId: string): Promise<Subscription | null> {
    if (!isPersistableUserId(userId)) return null;
    const { rows } = await this.pool.query(
      'select * from subscription where user_id = $1 order by created_at desc limit 1',
      [userId]
    );
    return rows[0] ? rowToSub(rows[0]) : null;
  }

  async upsertSubscription(subscription: Subscription): Promise<void> {
    await this.pool.query(
      `insert into subscription (
        id, user_id, org_id, paddle_subscription_id, paddle_customer_id, status, plan_revision_id,
        current_period_end, created_at, canceled_at
      ) values ($1,$2,$3,$4,$5,$6,$7,to_timestamp($8/1000.0),to_timestamp($9/1000.0),$10)
      on conflict (id) do update set
        paddle_subscription_id = excluded.paddle_subscription_id,
        paddle_customer_id = coalesce(excluded.paddle_customer_id, subscription.paddle_customer_id),
        status = excluded.status,
        plan_revision_id = excluded.plan_revision_id,
        current_period_end = excluded.current_period_end,
        canceled_at = excluded.canceled_at`,
      [
        subscription.id,
        subscription.userId,
        subscription.orgId,
        subscription.paddleSubscriptionId,
        subscription.paddleCustomerId,
        subscription.status,
        subscription.planRevisionId,
        subscription.currentPeriodEnd,
        subscription.createdAt,
        subscription.canceledAt ? new Date(subscription.canceledAt) : null,
      ]
    );
  }

  async getTrialGrant(userId: string): Promise<TrialGrant | null> {
    if (!isPersistableUserId(userId)) return null;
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
    if (!isPersistableUserId(userId)) {
      return emptyRollup(
        userId,
        resolveUsagePeriod({ subscription: null, trial: null, planRevision: null })
      );
    }
    const period = await this.resolveUsagePeriodForUser(userId);
    const rollup = await this.aggregateUsageFromEvents(userId, period);
    const user = await this.getAppUser(userId);
    if (user) {
      await this.reconcileUsageRollupRow(userId, period, rollup);
    }
    return rollup;
  }

  /** Authoritative per-period totals from the append-only event log. */
  private async aggregateUsageFromEvents(
    userId: string,
    period: Awaited<ReturnType<PostgresStore['resolveUsagePeriodForUser']>>
  ): Promise<UsageRollup> {
    const { rows } = await this.pool.query(
      `select kind, billable_seconds, est_cost_usd, in_tokens, out_tokens
       from usage_event
       where user_id = $1
         and created_at >= to_timestamp($2 / 1000.0)
         and created_at < to_timestamp($3 / 1000.0)`,
      [userId, period.periodStart, period.periodEnd]
    );

    let minutesUsed = 0;
    let aiCreditsUsed = 0;
    for (const r of rows) {
      const { minutes, aiCredits } = usageDeltasFromEvent({
        clientEventId: '',
        userId,
        kind: r.kind,
        meetingId: null,
        billableSeconds: r.billable_seconds ?? undefined,
        inTokens: r.in_tokens ?? undefined,
        outTokens: r.out_tokens ?? undefined,
        estCostUsd: Number(r.est_cost_usd ?? 0),
        createdAt: 0,
      });
      minutesUsed += minutes;
      aiCreditsUsed += aiCredits;
    }

    return {
      userId,
      periodStart: period.periodStart,
      periodEnd: period.periodEnd,
      minutesUsed,
      aiCreditsUsed,
    };
  }

  /** Keep the rollup cache aligned with the event log (repairs drift after partial writes). */
  private async reconcileUsageRollupRow(
    userId: string,
    period: Awaited<ReturnType<PostgresStore['resolveUsagePeriodForUser']>>,
    rollup: UsageRollup
  ): Promise<void> {
    await this.pool.query(
      `insert into usage_rollup (
        user_id, period_start, period_end, minutes_used, ai_credits_used
      ) values ($1, to_timestamp($2 / 1000.0), to_timestamp($3 / 1000.0), $4, $5)
      on conflict (user_id, period_start) do update set
        minutes_used = excluded.minutes_used,
        ai_credits_used = excluded.ai_credits_used,
        period_end = excluded.period_end`,
      [userId, period.periodStart, period.periodEnd, rollup.minutesUsed, rollup.aiCreditsUsed]
    );
  }

  private async resolveUsagePeriodForUser(userId: string, nowMs = Date.now()) {
    const subscription = await this.getSubscriptionByUser(userId);
    const billable =
      subscription && (subscription.status === 'active' || subscription.status === 'trialing');
    const trial = billable ? null : await this.getTrialGrant(userId);
    let planRevision = null;
    if (subscription && billable) {
      const revisions = await this.listPlanRevisions();
      planRevision = revisions.find((r) => r.id === subscription.planRevisionId) ?? null;
    }
    const period = resolveUsagePeriod({
      subscription: billable ? subscription : null,
      trial,
      planRevision,
    });
    // Paddle may lag advancing currentPeriodEnd; keep counting usage through "now".
    if (billable && subscription && period.periodEnd < nowMs) {
      return { ...period, periodEnd: nowMs + 60_000 };
    }
    return period;
  }

  async recordUsageEvents(
    userId: string,
    events: readonly UsageEvent[]
  ): Promise<{ accepted: number; duplicates: number; ackedIds: string[] }> {
    if (!isPersistableUserId(userId)) {
      // Non-persistable ids (dev tokens) are reported as durably acked so the
      // client outbox does not retry forever, but nothing is stored.
      return {
        accepted: 0,
        duplicates: events.length,
        ackedIds: events.map((e) => e.clientEventId),
      };
    }
    if (events.length === 0) return { accepted: 0, duplicates: 0, ackedIds: [] };
    const period = await this.resolveUsagePeriodForUser(userId);
    let accepted = 0;
    let duplicates = 0;
    const ackedIds: string[] = [];
    for (const e of events) {
      // Each event's insert + rollup increment are one transaction so a crash
      // can never leave the rollup over-counting (or the event without its
      // rollup delta). The (user_id, client_event_id) unique index keeps it
      // idempotent across retries.
      const client = await this.pool.connect();
      try {
        await client.query('begin');
        const res = await client.query(
          `insert into usage_event (
            user_id, client_event_id, kind, meeting_id, billable_seconds,
            in_tokens, out_tokens, est_cost_usd, created_at, metadata
          ) values ($1,$2,$3,$4,$5,$6,$7,$8,to_timestamp($9/1000.0),$10::jsonb)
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
            e.metadata ? JSON.stringify(e.metadata) : null,
          ]
        );
        if (res.rowCount === 0) {
          await client.query('commit');
          duplicates += 1;
          ackedIds.push(e.clientEventId);
          continue;
        }
        const { minutes, aiCredits } = usageDeltasFromEvent(e);
        if (minutes !== 0 || aiCredits !== 0) {
          await client.query(
            `insert into usage_rollup (
              user_id, period_start, period_end, minutes_used, ai_credits_used
            ) values ($1, to_timestamp($2 / 1000.0), to_timestamp($3 / 1000.0), $4, $5)
            on conflict (user_id, period_start) do update set
              minutes_used = usage_rollup.minutes_used + excluded.minutes_used,
              ai_credits_used = usage_rollup.ai_credits_used + excluded.ai_credits_used,
              period_end = excluded.period_end`,
            [userId, period.periodStart, period.periodEnd, minutes, aiCredits]
          );
        }
        await client.query('commit');
        accepted += 1;
        ackedIds.push(e.clientEventId);
      } catch (err) {
        await client.query('rollback').catch(() => {});
        throw err;
      } finally {
        client.release();
      }
    }
    return { accepted, duplicates, ackedIds };
  }

  async getUsageAdjustmentTotals(
    userId: string,
    periodStart: number,
    _periodEnd: number
  ): Promise<UsageAdjustmentTotals> {
    if (!isPersistableUserId(userId)) {
      return {
        bonusMinutes: 0,
        bonusAiCredits: 0,
        reducedMinutes: 0,
        reducedAiCredits: 0,
      };
    }
    // LUM-0238: match by the window's stable identity — period_start alone.
    // A lagged subscription period has its end extended to "now" on every
    // read (resolveUsagePeriodForUser), so an adjustment stamped with that
    // moving end could never be matched again by exact equality.
    // period_start does not move during lag, and changes when the period
    // genuinely rolls, so old grants age out of the new window.
    const { rows } = await this.pool.query(
      `select direction,
              coalesce(sum(minutes), 0)::int as minutes,
              coalesce(sum(ai_credits), 0)::int as ai_credits
       from usage_admin_adjustment
       where user_id = $1
         and period_start = to_timestamp($2 / 1000.0)
       group by direction`,
      [userId, periodStart]
    );
    const totals: UsageAdjustmentTotals = {
      bonusMinutes: 0,
      bonusAiCredits: 0,
      reducedMinutes: 0,
      reducedAiCredits: 0,
    };
    for (const r of rows) {
      if (r.direction === 'bonus') {
        totals.bonusMinutes = Number(r.minutes);
        totals.bonusAiCredits = Number(r.ai_credits);
      } else {
        totals.reducedMinutes = Number(r.minutes);
        totals.reducedAiCredits = Number(r.ai_credits);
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
    if (!isPersistableUserId(args.userId)) {
      throw new Error('user_not_persistable');
    }
    const { rows } = await this.pool.query(
      `insert into usage_admin_adjustment (
        user_id, period_start, period_end, direction, minutes, ai_credits, actor_user_id
      ) values (
        $1, to_timestamp($2 / 1000.0), to_timestamp($3 / 1000.0), $4, $5, $6, $7
      )
      returning id, user_id, period_start, period_end, direction, minutes, ai_credits, actor_user_id, created_at`,
      [
        args.userId,
        args.periodStart,
        args.periodEnd,
        args.direction,
        args.minutes,
        args.aiCredits,
        args.actorUserId,
      ]
    );
    const r = rows[0];
    return {
      id: String(r.id),
      userId: r.user_id,
      periodStart: new Date(r.period_start).getTime(),
      periodEnd: new Date(r.period_end).getTime(),
      direction: r.direction,
      minutes: r.minutes,
      aiCredits: r.ai_credits,
      actorUserId: r.actor_user_id,
      createdAt: new Date(r.created_at).getTime(),
    };
  }

  async listUsageAdjustmentsInRange(fromMs: number, toMs: number): Promise<UsageAdminAdjustment[]> {
    const { rows } = await this.pool.query(
      `select id, user_id, period_start, period_end, direction, minutes, ai_credits, actor_user_id, created_at
       from usage_admin_adjustment
       where created_at >= to_timestamp($1 / 1000.0)
         and created_at < to_timestamp($2 / 1000.0)
       order by created_at desc`,
      [fromMs, toMs]
    );
    return rows.map(rowToUsageAdjustment);
  }

  async countUsageEventsBefore(beforeMs: number): Promise<number> {
    const { rows } = await this.pool.query(
      'select count(*)::int as n from usage_event where created_at < to_timestamp($1 / 1000.0)',
      [beforeMs]
    );
    return rows[0]?.n ?? 0;
  }

  async countApiCallLogsBefore(beforeMs: number): Promise<number> {
    const { rows } = await this.pool.query(
      'select count(*)::int as n from api_call_log where created_at < to_timestamp($1 / 1000.0)',
      [beforeMs]
    );
    return rows[0]?.n ?? 0;
  }

  async countAuditLogsBefore(beforeMs: number): Promise<number> {
    const { rows } = await this.pool.query(
      'select count(*)::int as n from audit_log where created_at < to_timestamp($1 / 1000.0)',
      [beforeMs]
    );
    return rows[0]?.n ?? 0;
  }

  async upsertBillingTransaction(transaction: BillingTransaction): Promise<void> {
    await this.pool.query(
      `insert into billing_transaction (
        id, paddle_transaction_id, user_id, paddle_customer_id, paddle_subscription_id,
        kind, status, plan_revision_id, plan_slug, plan_display_name, billing_interval,
        gross_amount_usd, fee_amount_usd, net_amount_usd, discount_usd, currency,
        payment_gateway, payment_method_type, description, paddle_event_id, occurred_at, created_at
      ) values (
        $1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,
        to_timestamp($21/1000.0), to_timestamp($22/1000.0)
      )
      on conflict (paddle_transaction_id) do update set
        status = excluded.status,
        gross_amount_usd = excluded.gross_amount_usd,
        fee_amount_usd = excluded.fee_amount_usd,
        net_amount_usd = excluded.net_amount_usd,
        discount_usd = excluded.discount_usd,
        payment_method_type = excluded.payment_method_type,
        description = excluded.description,
        paddle_event_id = coalesce(excluded.paddle_event_id, billing_transaction.paddle_event_id)`,
      [
        transaction.id,
        transaction.paddleTransactionId,
        transaction.userId,
        transaction.paddleCustomerId,
        transaction.paddleSubscriptionId,
        transaction.kind,
        transaction.status,
        transaction.planRevisionId,
        transaction.planSlug,
        transaction.planDisplayName,
        transaction.billingInterval,
        transaction.grossAmountUsd,
        transaction.feeAmountUsd,
        transaction.netAmountUsd,
        transaction.discountUsd,
        transaction.currency,
        transaction.paymentGateway,
        transaction.paymentMethodType,
        transaction.description,
        transaction.paddleEventId,
        transaction.occurredAt,
        transaction.createdAt,
      ]
    );
  }

  async listBillingTransactions(args: {
    fromMs?: number;
    toMs?: number;
    userId?: string;
    status?: BillingTransaction['status'];
    limit?: number;
  }): Promise<BillingTransaction[]> {
    const clauses: string[] = [];
    const params: unknown[] = [];
    let idx = 1;
    if (args.fromMs !== undefined) {
      clauses.push(`occurred_at >= to_timestamp($${idx++} / 1000.0)`);
      params.push(args.fromMs);
    }
    if (args.toMs !== undefined) {
      clauses.push(`occurred_at < to_timestamp($${idx++} / 1000.0)`);
      params.push(args.toMs);
    }
    if (args.userId) {
      clauses.push(`user_id = $${idx++}`);
      params.push(args.userId);
    }
    if (args.status) {
      clauses.push(`status = $${idx++}`);
      params.push(args.status);
    }
    const where = clauses.length > 0 ? `where ${clauses.join(' and ')}` : '';
    const limit = args.limit ?? 500;
    params.push(limit);
    const { rows } = await this.pool.query(
      `select * from billing_transaction ${where} order by occurred_at desc limit $${idx}`,
      params
    );
    return rows.map(rowToBillingTransaction);
  }

  async getActiveSessionCount(userId: string): Promise<number> {
    if (!isPersistableUserId(userId)) return 0;
    // A session with no heartbeat within the TTL is dead — never count it as
    // active (an orphaned slot must not show the user as "already streaming").
    const { rows } = await this.pool.query(
      `select count(*)::int as n
       from live_session
       where user_id = $1
         and closed_at is null
         and coalesce(last_seen_at, opened_at) >= now() - make_interval(secs => $2::double precision)`,
      [userId, STALE_LIVE_SESSION_TTL_MS / 1000]
    );
    return Number(rows[0]?.n ?? 0);
  }

  async getActiveSessionCounts(userIds: string[]): Promise<Map<string, number>> {
    const out = new Map<string, number>();
    const ids = userIds.filter(isPersistableUserId);
    if (ids.length === 0) return out;
    // Same liveness filter as getActiveSessionCount, aggregated for all users in
    // one round trip (was one query per user on the admin user list — LUM-0013).
    const { rows } = await this.pool.query(
      `select user_id, count(*)::int as n
       from live_session
       where user_id = any($1::uuid[])
         and closed_at is null
         and coalesce(last_seen_at, opened_at) >= now() - make_interval(secs => $2::double precision)
       group by user_id`,
      [ids, STALE_LIVE_SESSION_TTL_MS / 1000]
    );
    for (const r of rows as Array<{ user_id: string; n: number }>) {
      out.set(String(r.user_id), Number(r.n));
    }
    return out;
  }

  async bumpSession(userId: string, sessionId: string): Promise<void> {
    if (!isPersistableUserId(userId)) return;
    await this.pool.query(
      `update live_session set last_seen_at = now()
       where user_id = $1 and session_id = $2 and closed_at is null`,
      [userId, sessionId]
    );
  }

  async openSession(userId: string, sessionId: string): Promise<void> {
    if (!isPersistableUserId(userId)) return;
    const generation = randomUUID();
    await this.pool.query(
      `insert into live_session
         (user_id, session_id, opened_at, last_seen_at, closed_at, vendor_id, generation_id)
       values ($1, $2, now(), now(), null, null, $3)
       on conflict (user_id, session_id) do update set
         opened_at = excluded.opened_at,
         last_seen_at = now(),
         closed_at = null,
         vendor_id = null,
         generation_id = excluded.generation_id`,
      [userId, sessionId, generation]
    );
  }

  async tryOpenSession(
    userId: string,
    sessionId: string,
    concurrencyLimit: number
  ): Promise<LiveSessionReservation | null> {
    if (!isPersistableUserId(userId)) return null;
    const limit = Math.max(0, Math.floor(concurrencyLimit));
    if (limit <= 0) return null;
    const generation = randomUUID();
    const client = await this.pool.connect();
    try {
      await client.query('begin');
      // Serialize reservations for a user so count+insert cannot race across
      // concurrent token-mint requests. hashtextextended is stable within PG and
      // advisory locks are scoped to this transaction.
      await client.query('select pg_advisory_xact_lock(hashtextextended($1, 0))', [
        `live_session:${userId}`,
      ]);
      const staleSecs = STALE_LIVE_SESSION_TTL_MS / 1000;
      // Reap this user's dead sessions (no heartbeat within the TTL) before
      // counting, so an ungraceful exit that skipped /session/close can't hold
      // the slot forever. The reservation for THIS session heartbeats it below.
      await client.query(
        `update live_session set closed_at = now()
         where user_id = $1 and closed_at is null and session_id <> $2
           and coalesce(last_seen_at, opened_at) < now() - make_interval(secs => $3::double precision)`,
        [userId, sessionId, staleSecs]
      );
      const existing = await client.query(
        `select vendor_id, generation_id from live_session
         where user_id = $1 and session_id = $2 and closed_at is null`,
        [userId, sessionId]
      );
      if (existing.rowCount && existing.rowCount > 0) {
        // Re-mint for the same session (reconnect): refresh liveness, stay open.
        await client.query(
          `update live_session set last_seen_at = now()
           where user_id = $1 and session_id = $2 and closed_at is null`,
          [userId, sessionId]
        );
        await client.query('commit');
        return {
          state: 'refreshed',
          generation: (existing.rows[0]?.generation_id as string | null | undefined) ?? null,
          vendor: (existing.rows[0]?.vendor_id as string | null | undefined) ?? null,
        };
      }
      const { rows } = await client.query(
        `select count(*)::int as n
         from live_session
         where user_id = $1
           and closed_at is null`,
        [userId]
      );
      if (Number(rows[0]?.n ?? 0) >= limit) {
        await client.query('rollback');
        return null;
      }
      await client.query(
        `insert into live_session
           (user_id, session_id, opened_at, last_seen_at, closed_at, vendor_id, generation_id)
         values ($1, $2, now(), now(), null, null, $3)
         on conflict (user_id, session_id) do update set
           opened_at = excluded.opened_at,
           last_seen_at = now(),
           closed_at = null,
           vendor_id = null,
           generation_id = excluded.generation_id`,
        [userId, sessionId, generation]
      );
      await client.query('commit');
      return { state: 'opened', generation };
    } catch (err) {
      await client.query('rollback').catch(() => {});
      throw err;
    } finally {
      client.release();
    }
  }

  async finalizeSessionGrant(
    userId: string,
    sessionId: string,
    generation: string,
    vendor: string
  ): Promise<string | null> {
    if (!isPersistableUserId(userId)) return null;
    const { rows } = await this.pool.query(
      `update live_session
       set vendor_id = coalesce(vendor_id, $4),
           last_seen_at = now()
       where user_id = $1 and session_id = $2 and generation_id = $3::uuid
         and closed_at is null
         and coalesce(last_seen_at, opened_at) >=
           now() - make_interval(secs => $5::double precision)
       returning vendor_id`,
      [userId, sessionId, generation, vendor, STALE_LIVE_SESSION_TTL_MS / 1000]
    );
    return (rows[0]?.vendor_id as string | null | undefined) ?? null;
  }

  async closeSession(userId: string, sessionId: string): Promise<void> {
    if (!isPersistableUserId(userId)) return;
    await this.pool.query(
      `update live_session
       set closed_at = coalesce(closed_at, now())
       where user_id = $1 and session_id = $2`,
      [userId, sessionId]
    );
  }

  async closeSessionGeneration(
    userId: string,
    sessionId: string,
    generation: string
  ): Promise<void> {
    if (!isPersistableUserId(userId)) return;
    await this.pool.query(
      `update live_session
       set closed_at = coalesce(closed_at, now())
       where user_id = $1 and session_id = $2 and generation_id = $3::uuid
         and closed_at is null`,
      [userId, sessionId, generation]
    );
  }

  async getGlobalConfigDefaults(): Promise<GlobalConfigDefaults> {
    const { rows } = await this.pool.query('select * from app_config where id = 1');
    const r = rows[0];
    if (!r) return {};
    const defaults: GlobalConfigDefaults = {};
    if (r.recap_model) defaults.recapModel = r.recap_model;
    if (r.chat_model) defaults.chatModel = r.chat_model;
    if (r.max_speakers !== null && r.max_speakers !== undefined)
      defaults.maxSpeakers = r.max_speakers;
    if (r.speaker_threshold !== null && r.speaker_threshold !== undefined) {
      defaults.speakerThreshold = Number(r.speaker_threshold);
    }
    if (r.acoustic_match_threshold !== null && r.acoustic_match_threshold !== undefined) {
      defaults.acousticMatchThreshold = Number(r.acoustic_match_threshold);
    }
    if (r.local_context_advance_ms !== null && r.local_context_advance_ms !== undefined) {
      defaults.localContextAdvanceMs = Number(r.local_context_advance_ms);
    }
    if (r.speaker_identity_source !== null && r.speaker_identity_source !== undefined) {
      defaults.speakerIdentitySource = r.speaker_identity_source as 'vendor' | 'local';
    }
    if (r.soniox_endpointing && typeof r.soniox_endpointing === 'object') {
      defaults.sonioxEndpointing = r.soniox_endpointing;
    }
    if (r.post_meeting_batch_enabled !== null && r.post_meeting_batch_enabled !== undefined) {
      defaults.postMeetingBatchEnabled = Boolean(r.post_meeting_batch_enabled);
    }
    return defaults;
  }

  async setGlobalConfigDefaults(defaults: GlobalConfigDefaults): Promise<void> {
    await this.pool.query(
      `insert into app_config (
         id, recap_model, chat_model, max_speakers, speaker_threshold,
         acoustic_match_threshold, local_context_advance_ms, post_meeting_batch_enabled,
         speaker_identity_source, soniox_endpointing, updated_at
       )
       values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10::jsonb,now())
       on conflict (id) do update set
         recap_model = excluded.recap_model,
         chat_model = excluded.chat_model,
         max_speakers = excluded.max_speakers,
         speaker_threshold = excluded.speaker_threshold,
         acoustic_match_threshold = excluded.acoustic_match_threshold,
         local_context_advance_ms = excluded.local_context_advance_ms,
         post_meeting_batch_enabled = excluded.post_meeting_batch_enabled,
         speaker_identity_source = excluded.speaker_identity_source,
         soniox_endpointing = excluded.soniox_endpointing,
         updated_at = now()`,
      [
        // id is deliberately fixed: app_config is the global singleton.
        1,
        defaults.recapModel ?? null,
        defaults.chatModel ?? null,
        defaults.maxSpeakers ?? null,
        defaults.speakerThreshold ?? null,
        defaults.acousticMatchThreshold ?? null,
        defaults.localContextAdvanceMs ?? null,
        defaults.postMeetingBatchEnabled ?? null,
        defaults.speakerIdentitySource ?? null,
        defaults.sonioxEndpointing ? JSON.stringify(defaults.sonioxEndpointing) : null,
      ]
    );
  }

  async getRoutingPolicySnapshot(): Promise<RoutingPolicySnapshot> {
    const { rows } = await this.pool.query(
      'select routing_policy, routing_policy_version from app_config where id = 1'
    );
    return {
      policy: rows[0]?.routing_policy ?? null,
      revision: Number(rows[0]?.routing_policy_version ?? 0),
    };
  }

  async initializeRoutingPolicy(policy: VendorRoutingPolicy): Promise<boolean> {
    const result = await this.pool.query(
      `insert into app_config (id, routing_policy, routing_policy_version)
       values (1, $1::jsonb, $2)
       on conflict (id) do update
         set routing_policy = excluded.routing_policy,
             routing_policy_version = excluded.routing_policy_version,
             updated_at = now()
         where app_config.routing_policy is null
       returning routing_policy_version`,
      [JSON.stringify(policy), policy.version]
    );
    return (result.rowCount ?? 0) === 1;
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
    if (args.policy.version !== args.expectedRevision + 1) {
      throw new Error('routing policy version must advance exactly once');
    }
    const client = await this.pool.connect();
    try {
      await client.query('begin');
      const locked = await client.query(
        'select routing_policy_version from app_config where id = 1 for update'
      );
      const currentRevision = Number(locked.rows[0]?.routing_policy_version ?? 0);
      if (currentRevision !== args.expectedRevision) {
        await client.query('rollback');
        return { status: 'conflict', currentRevision };
      }
      const updated = await client.query(
        `update app_config
           set routing_policy = $1::jsonb,
               routing_policy_version = $2,
               updated_at = now()
         where id = 1 and routing_policy_version = $3
         returning routing_policy_version`,
        [JSON.stringify(args.policy), args.policy.version, args.expectedRevision]
      );
      if ((updated.rowCount ?? 0) !== 1) {
        throw new Error('routing policy compare-and-set invariant failed');
      }
      await client.query(
        `insert into audit_log (actor_user_id, action, target, detail)
         values ($1,$2,$3,$4::jsonb)`,
        [
          args.audit.actorUserId,
          args.audit.action,
          args.audit.target,
          JSON.stringify(args.audit.detail),
        ]
      );
      await client.query('commit');
      return { status: 'applied', revision: args.policy.version };
    } catch (error) {
      await client.query('rollback');
      throw error;
    } finally {
      client.release();
    }
  }

  async getUserConfigOverride(userId: string): Promise<UserConfigOverride | null> {
    if (!isPersistableUserId(userId)) return null;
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

  async clearUserConfigOverride(userId: string): Promise<void> {
    await this.pool.query('delete from app_config_override where user_id = $1', [userId]);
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
    }>
  > {
    const { rows } = await this.pool.query(
      `select kind,
              metadata->>'channel' as channel,
              count(*)::int as event_count,
              coalesce(sum(billable_seconds), 0)::int as billable_seconds,
              coalesce(sum(in_tokens), 0)::int as in_tokens,
              coalesce(sum(out_tokens), 0)::int as out_tokens,
              coalesce(sum(est_cost_usd), 0)::float as est_cost_usd
       from usage_event
       where created_at >= to_timestamp($1 / 1000.0)
         and created_at < to_timestamp($2 / 1000.0)
       group by kind, metadata->>'channel'
       order by est_cost_usd desc`,
      [sinceMs, untilMs]
    );
    return rows.map((r) => ({
      kind: r.kind as string,
      channel: r.channel != null ? (r.channel as string) : null,
      eventCount: Number(r.event_count),
      billableSeconds: Number(r.billable_seconds),
      inTokens: Number(r.in_tokens),
      outTokens: Number(r.out_tokens),
      estCostUsd: Number(r.est_cost_usd),
    }));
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
    const { rows } = await this.pool.query(
      `select kind,
              count(*)::int as event_count,
              coalesce(sum(billable_seconds), 0)::int as billable_seconds,
              coalesce(sum(in_tokens), 0)::int as in_tokens,
              coalesce(sum(out_tokens), 0)::int as out_tokens,
              coalesce(sum(est_cost_usd), 0)::float as est_cost_usd
       from usage_event
       where created_at >= to_timestamp($1 / 1000.0)
       group by kind
       order by est_cost_usd desc`,
      [sinceMs]
    );
    return rows.map((r) => ({
      kind: r.kind as string,
      eventCount: Number(r.event_count),
      billableSeconds: Number(r.billable_seconds),
      inTokens: Number(r.in_tokens),
      outTokens: Number(r.out_tokens),
      estCostUsd: Number(r.est_cost_usd),
    }));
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

  async createLiveRateCard(card: ProviderRateCard, audit: RateCardAuditInput): Promise<boolean> {
    return insertMissingRateCard(this.pool, card, audit);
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

  async claimWebhook(eventId: string): Promise<boolean> {
    const res = await this.pool.query(
      'insert into webhook_event (event_id) values ($1) on conflict do nothing returning event_id',
      [eventId]
    );
    return (res.rowCount ?? 0) > 0;
  }

  async releaseWebhookClaim(eventId: string): Promise<void> {
    await this.pool.query('delete from webhook_event where event_id = $1', [eventId]);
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

  async upsertVendorBillingSnapshot(snapshot: VendorBillingSnapshot): Promise<void> {
    await this.pool.query(
      `insert into vendor_billing_snapshot (
        id, provider, period_start, period_end, billable_seconds,
        in_tokens, out_tokens, reported_cost_usd, source, fetched_at, usage_breakdown
      ) values ($1,$2,to_timestamp($3/1000.0),to_timestamp($4/1000.0),$5,$6,$7,$8,$9,to_timestamp($10/1000.0),$11::jsonb)
      on conflict (id) do update set
        provider = excluded.provider,
        period_start = excluded.period_start,
        period_end = excluded.period_end,
        billable_seconds = excluded.billable_seconds,
        in_tokens = excluded.in_tokens,
        out_tokens = excluded.out_tokens,
        reported_cost_usd = excluded.reported_cost_usd,
        source = excluded.source,
        fetched_at = excluded.fetched_at,
        usage_breakdown = excluded.usage_breakdown`,
      [
        snapshot.id,
        snapshot.provider,
        snapshot.periodStart,
        snapshot.periodEnd,
        snapshot.billableSeconds,
        snapshot.inTokens,
        snapshot.outTokens,
        snapshot.reportedCostUsd,
        snapshot.source,
        snapshot.fetchedAt,
        snapshot.usageBreakdown ? JSON.stringify(snapshot.usageBreakdown) : null,
      ]
    );
  }

  async listVendorBillingSnapshots(args: {
    periodStart: number;
    periodEnd: number;
  }): Promise<VendorBillingSnapshot[]> {
    const { rows } = await this.pool.query(
      `select * from vendor_billing_snapshot
       where period_start < to_timestamp($2/1000.0)
         and period_end > to_timestamp($1/1000.0)
       order by fetched_at desc`,
      [args.periodStart, args.periodEnd]
    );
    return rows.map(rowToVendorSnapshot);
  }

  async upsertConfigRollout(job: ConfigRolloutJob): Promise<void> {
    await this.pool.query(
      `insert into config_rollout (
        id, status, canary_fraction, target, override, replace,
        applied_user_ids, cohort_user_ids, actor_user_id, created_at, updated_at
      ) values ($1,$2,$3,$4::jsonb,$5::jsonb,$6,$7::jsonb,$8::jsonb,$9,to_timestamp($10/1000.0),to_timestamp($11/1000.0))
      on conflict (id) do update set
        status = excluded.status,
        canary_fraction = excluded.canary_fraction,
        target = excluded.target,
        override = excluded.override,
        replace = excluded.replace,
        applied_user_ids = excluded.applied_user_ids,
        cohort_user_ids = excluded.cohort_user_ids,
        actor_user_id = excluded.actor_user_id,
        updated_at = excluded.updated_at`,
      [
        job.id,
        job.status,
        job.canaryFraction,
        JSON.stringify(job.target),
        JSON.stringify(job.override),
        job.replace,
        JSON.stringify(job.appliedUserIds),
        JSON.stringify(job.cohortUserIds),
        job.actorUserId,
        job.createdAt,
        job.updatedAt,
      ]
    );
  }

  async getConfigRollout(id: string): Promise<ConfigRolloutJob | null> {
    const { rows } = await this.pool.query('select * from config_rollout where id = $1', [id]);
    return rows[0] ? rowToConfigRollout(rows[0]) : null;
  }

  async listConfigRollouts(limit = 50): Promise<ConfigRolloutJob[]> {
    const { rows } = await this.pool.query(
      'select * from config_rollout order by updated_at desc limit $1',
      [limit]
    );
    return rows.map(rowToConfigRollout);
  }

  async appendApiCallLog(entry: ApiCallLogEntry): Promise<void> {
    await this.pool.query(
      `insert into api_call_log (
        id, request_id, user_id, user_email, provider, operation, channel,
        meeting_id, session_id, status, http_status, duration_ms,
        billable_seconds, in_tokens, out_tokens, est_cost_usd, error_code,
        metadata, created_at
      ) values (
        $1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18::jsonb,to_timestamp($19/1000.0)
      )`,
      [
        entry.id,
        entry.requestId,
        entry.userId,
        entry.userEmail,
        entry.provider,
        entry.operation,
        entry.channel,
        entry.meetingId,
        entry.sessionId,
        entry.status,
        entry.httpStatus,
        entry.durationMs,
        entry.billableSeconds,
        entry.inTokens,
        entry.outTokens,
        entry.estCostUsd,
        entry.errorCode,
        JSON.stringify(entry.metadata ?? {}),
        entry.createdAt,
      ]
    );
  }

  async listApiCallLogs(
    query: ApiCallLogQuery & { limit: number; offset: number }
  ): Promise<ApiCallLogListResponse> {
    const clauses: string[] = [];
    const params: unknown[] = [];
    let idx = 1;
    if (query.userId) {
      clauses.push(`user_id = $${idx++}`);
      params.push(query.userId);
    }
    if (query.userEmail) {
      clauses.push(`user_email ilike $${idx++}`);
      params.push(`%${query.userEmail}%`);
    }
    if (query.provider) {
      clauses.push(`provider = $${idx++}`);
      params.push(query.provider);
    }
    if (query.operation) {
      clauses.push(`operation = $${idx++}`);
      params.push(query.operation);
    }
    if (query.status) {
      clauses.push(`status = $${idx++}`);
      params.push(query.status);
    }
    if (query.meetingId) {
      clauses.push(`meeting_id = $${idx++}`);
      params.push(query.meetingId);
    }
    if (query.fromMs !== undefined) {
      clauses.push(`created_at >= to_timestamp($${idx++} / 1000.0)`);
      params.push(query.fromMs);
    }
    if (query.toMs !== undefined) {
      clauses.push(`created_at < to_timestamp($${idx++} / 1000.0)`);
      params.push(query.toMs);
    }
    const where = clauses.length > 0 ? `where ${clauses.join(' and ')}` : '';
    const countRes = await this.pool.query(
      `select count(*)::int as total from api_call_log ${where}`,
      params
    );
    const total = Number(countRes.rows[0]?.total ?? 0);
    const listParams = [...params, query.limit, query.offset];
    const { rows } = await this.pool.query(
      `select * from api_call_log ${where}
       order by created_at desc
       limit $${idx++} offset $${idx++}`,
      listParams
    );
    return {
      entries: rows.map(rowToApiCallLog),
      total,
      limit: query.limit,
      offset: query.offset,
    };
  }

  async upsertSpeakerCorrection(
    userId: string,
    write: SpeakerCorrectionWrite
  ): Promise<
    | { status: 'applied'; correction: SpeakerCorrection }
    | { status: 'conflict'; server: SpeakerCorrection }
  > {
    const { baseRevision, ...content } = write;
    if (!isPersistableUserId(userId)) {
      // Dev-auth users are not uuid-backed; report absence rather than lying.
      return { status: 'conflict', server: { ...content, revision: 0 } };
    }
    // Atomic OCC, split by intent so a baseRevision > 0 write against a missing
    // row conflicts instead of silently creating (matches the memory store):
    // create (base 0) inserts only when absent; update touches only the row
    // whose stored revision equals baseRevision.
    const values = [
      userId,
      content.id,
      content.meetingId,
      content.segmentRef,
      content.fromLabel,
      content.toLabel,
      content.namedSpeakerId,
      content.correctedAt,
      content.deviceId,
    ];
    const { rows } =
      baseRevision === 0
        ? await this.pool.query(
            `insert into speaker_correction
               (user_id, id, meeting_id, segment_ref, from_label, to_label,
                named_speaker_id, corrected_at, device_id, revision, updated_at)
             values ($1,$2,$3,$4,$5,$6,$7,to_timestamp($8/1000.0),$9,1,now())
             on conflict (user_id, id) do nothing
             returning *`,
            values
          )
        : await this.pool.query(
            `update speaker_correction set
               meeting_id = $3,
               segment_ref = $4,
               from_label = $5,
               to_label = $6,
               named_speaker_id = $7,
               corrected_at = to_timestamp($8/1000.0),
               device_id = $9,
               revision = $10,
               updated_at = now()
             where user_id = $1 and id = $2 and revision = $11
             returning *`,
            [...values, baseRevision + 1, baseRevision]
          );
    if (rows[0]) return { status: 'applied', correction: rowToSpeakerCorrection(rows[0]) };
    // OCC refused the write (or insert path with baseRevision > 0): fetch the
    // server state; a retry whose content already matches is applied.
    const current = await this.pool.query(
      'select * from speaker_correction where user_id = $1 and id = $2',
      [userId, content.id]
    );
    const server = current.rows[0] ? rowToSpeakerCorrection(current.rows[0]) : null;
    if (!server) return { status: 'conflict', server: { ...content, revision: 0 } };
    const { revision: _rev, ...serverContent } = server;
    if (JSON.stringify(serverContent) === JSON.stringify(content)) {
      return { status: 'applied', correction: server };
    }
    return { status: 'conflict', server };
  }

  async listSpeakerCorrections(userId: string, meetingId?: string): Promise<SpeakerCorrection[]> {
    if (!isPersistableUserId(userId)) return [];
    const params: unknown[] = [userId];
    let where = 'user_id = $1';
    if (meetingId !== undefined) {
      params.push(meetingId);
      where += ' and meeting_id = $2';
    }
    const { rows } = await this.pool.query(
      `select * from speaker_correction where ${where} order by corrected_at asc`,
      params
    );
    return rows.map(rowToSpeakerCorrection);
  }

  async upsertNamedSpeaker(
    userId: string,
    write: NamedSpeakerWrite
  ): Promise<
    { status: 'applied'; speaker: NamedSpeaker } | { status: 'conflict'; server: NamedSpeaker }
  > {
    const { baseRevision, ...content } = write;
    if (!isPersistableUserId(userId)) {
      return { status: 'conflict', server: { ...content, revision: 0 } };
    }
    const values = [
      userId,
      content.id,
      content.displayName,
      content.embeddingRef,
      content.createdAt,
      content.updatedAt,
      content.deviceId,
    ];
    // Split create/update so a baseRevision > 0 write against a missing row
    // conflicts instead of silently creating (matches the memory store).
    const { rows } =
      baseRevision === 0
        ? await this.pool.query(
            `insert into named_speaker
               (user_id, id, display_name, embedding_ref, created_at, updated_at,
                device_id, revision, synced_at)
             values ($1,$2,$3,$4,to_timestamp($5/1000.0),to_timestamp($6/1000.0),$7,1,now())
             on conflict (user_id, id) do nothing
             returning *`,
            values
          )
        : await this.pool.query(
            `update named_speaker set
               display_name = $3,
               embedding_ref = $4,
               created_at = to_timestamp($5/1000.0),
               updated_at = to_timestamp($6/1000.0),
               device_id = $7,
               revision = $8,
               synced_at = now()
             where user_id = $1 and id = $2 and revision = $9
             returning *`,
            [...values, baseRevision + 1, baseRevision]
          );
    if (rows[0]) return { status: 'applied', speaker: rowToNamedSpeaker(rows[0]) };
    const current = await this.pool.query(
      'select * from named_speaker where user_id = $1 and id = $2',
      [userId, content.id]
    );
    const server = current.rows[0] ? rowToNamedSpeaker(current.rows[0]) : null;
    if (!server) return { status: 'conflict', server: { ...content, revision: 0 } };
    const { revision: _rev, ...serverContent } = server;
    if (JSON.stringify(serverContent) === JSON.stringify(content)) {
      return { status: 'applied', speaker: server };
    }
    return { status: 'conflict', server };
  }

  async listNamedSpeakers(userId: string): Promise<NamedSpeaker[]> {
    if (!isPersistableUserId(userId)) return [];
    const { rows } = await this.pool.query(
      'select * from named_speaker where user_id = $1 order by created_at asc',
      [userId]
    );
    return rows.map(rowToNamedSpeaker);
  }

  async upsertTranscriptAnnotation(
    userId: string,
    write: TranscriptAnnotationWrite
  ): Promise<
    | { status: 'applied'; annotation: TranscriptAnnotation }
    | { status: 'conflict'; server: TranscriptAnnotation }
  > {
    const { baseRevision, ...content } = write;
    if (!isPersistableUserId(userId)) {
      // Dev-auth users are not uuid-backed; report absence rather than lying.
      return { status: 'conflict', server: { ...content, revision: 0 } };
    }
    // Split create/update so a baseRevision > 0 write against a missing row
    // conflicts instead of silently creating (matches the memory store).
    const values = [
      userId,
      content.id,
      content.meetingId,
      content.anchor.segmentId,
      content.anchor.startWord,
      content.anchor.endSegmentId,
      content.anchor.endWord,
      content.kind,
      content.body,
      content.assignee,
      content.dueAt,
      content.resolvedAt,
      content.createdAt,
      content.updatedAt,
      content.deletedAt,
      content.deviceId,
    ];
    const { rows } =
      baseRevision === 0
        ? await this.pool.query(
            `insert into transcript_annotation
               (user_id, id, meeting_id, anchor_segment_id, anchor_start_word,
                anchor_end_segment_id, anchor_end_word, kind, body, assignee,
                due_at, resolved_at, created_at, updated_at, deleted_at,
                device_id, revision, synced_at)
             values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,
                     to_timestamp($11/1000.0),to_timestamp($12/1000.0),
                     to_timestamp($13/1000.0),to_timestamp($14/1000.0),
                     to_timestamp($15/1000.0),$16,1,now())
             on conflict (user_id, id) do nothing
             returning *`,
            values
          )
        : await this.pool.query(
            `update transcript_annotation set
               meeting_id = $3,
               anchor_segment_id = $4,
               anchor_start_word = $5,
               anchor_end_segment_id = $6,
               anchor_end_word = $7,
               kind = $8,
               body = $9,
               assignee = $10,
               due_at = to_timestamp($11/1000.0),
               resolved_at = to_timestamp($12/1000.0),
               created_at = to_timestamp($13/1000.0),
               updated_at = to_timestamp($14/1000.0),
               deleted_at = to_timestamp($15/1000.0),
               device_id = $16,
               revision = $17,
               synced_at = now()
             where user_id = $1 and id = $2 and revision = $18
             returning *`,
            [...values, baseRevision + 1, baseRevision]
          );
    if (rows[0]) return { status: 'applied', annotation: rowToTranscriptAnnotation(rows[0]) };
    // OCC refused the write (or insert path with baseRevision > 0): fetch the
    // server state; a retry whose content already matches is applied.
    const current = await this.pool.query(
      'select * from transcript_annotation where user_id = $1 and id = $2',
      [userId, content.id]
    );
    const server = current.rows[0] ? rowToTranscriptAnnotation(current.rows[0]) : null;
    if (!server) return { status: 'conflict', server: { ...content, revision: 0 } };
    const { revision: _rev, ...serverContent } = server;
    if (JSON.stringify(serverContent) === JSON.stringify(content)) {
      return { status: 'applied', annotation: server };
    }
    return { status: 'conflict', server };
  }

  async listTranscriptAnnotations(
    userId: string,
    filter: {
      meetingId?: string | undefined;
      kind?: AnnotationKind | undefined;
      openOnly?: boolean | undefined;
    }
  ): Promise<TranscriptAnnotation[]> {
    if (!isPersistableUserId(userId)) return [];
    const params: unknown[] = [userId];
    let where = 'user_id = $1';
    if (filter.meetingId !== undefined) {
      params.push(filter.meetingId);
      where += ` and meeting_id = $${params.length}`;
    }
    if (filter.kind !== undefined) {
      params.push(filter.kind);
      where += ` and kind = $${params.length}`;
    }
    if (filter.openOnly) {
      where += ' and resolved_at is null and deleted_at is null';
    }
    const { rows } = await this.pool.query(
      `select * from transcript_annotation where ${where} order by created_at asc`,
      params
    );
    return rows.map(rowToTranscriptAnnotation);
  }
}

function rowToNamedSpeaker(r: pg.QueryResultRow): NamedSpeaker {
  return {
    id: r.id,
    displayName: r.display_name,
    embeddingRef: r.embedding_ref ?? null,
    createdAt: new Date(r.created_at).getTime(),
    updatedAt: new Date(r.updated_at).getTime(),
    deviceId: r.device_id,
    revision: Number(r.revision),
  };
}

/**
 * Key order mirrors the `TranscriptAnnotation` schema declaration — the OCC
 * idempotent-retry check compares `JSON.stringify` of this object against the
 * incoming write content, and stringify is key-order sensitive.
 */
function rowToTranscriptAnnotation(r: pg.QueryResultRow): TranscriptAnnotation {
  return {
    id: r.id,
    meetingId: r.meeting_id,
    anchor: {
      segmentId: r.anchor_segment_id,
      startWord: Number(r.anchor_start_word),
      endSegmentId: r.anchor_end_segment_id,
      endWord: Number(r.anchor_end_word),
    },
    kind: r.kind,
    body: r.body,
    assignee: r.assignee ?? null,
    dueAt: r.due_at === null ? null : new Date(r.due_at).getTime(),
    resolvedAt: r.resolved_at === null ? null : new Date(r.resolved_at).getTime(),
    createdAt: new Date(r.created_at).getTime(),
    updatedAt: new Date(r.updated_at).getTime(),
    deletedAt: r.deleted_at === null ? null : new Date(r.deleted_at).getTime(),
    deviceId: r.device_id,
    revision: Number(r.revision),
  };
}

function rowToSpeakerCorrection(r: pg.QueryResultRow): SpeakerCorrection {
  return {
    id: r.id,
    meetingId: r.meeting_id,
    segmentRef: r.segment_ref,
    fromLabel: r.from_label,
    toLabel: r.to_label,
    namedSpeakerId: r.named_speaker_id ?? null,
    correctedAt: new Date(r.corrected_at).getTime(),
    deviceId: r.device_id,
    revision: Number(r.revision),
  };
}

function rowToVendorSnapshot(r: pg.QueryResultRow): VendorBillingSnapshot {
  const usageBreakdown = r.usage_breakdown;
  return {
    id: r.id,
    provider: r.provider,
    periodStart: new Date(r.period_start).getTime(),
    periodEnd: new Date(r.period_end).getTime(),
    billableSeconds: r.billable_seconds != null ? Number(r.billable_seconds) : null,
    inTokens: r.in_tokens != null ? Number(r.in_tokens) : null,
    outTokens: r.out_tokens != null ? Number(r.out_tokens) : null,
    reportedCostUsd: r.reported_cost_usd != null ? Number(r.reported_cost_usd) : null,
    source: r.source,
    fetchedAt: new Date(r.fetched_at).getTime(),
    ...(Array.isArray(usageBreakdown) ? { usageBreakdown } : {}),
  };
}

function rowToApiCallLog(r: pg.QueryResultRow): ApiCallLogEntry {
  return {
    id: r.id,
    requestId: r.request_id,
    userId: r.user_id,
    userEmail: r.user_email,
    provider: r.provider,
    operation: r.operation,
    channel: r.channel,
    meetingId: r.meeting_id,
    sessionId: r.session_id,
    status: r.status,
    httpStatus: r.http_status != null ? Number(r.http_status) : null,
    durationMs: Number(r.duration_ms),
    billableSeconds: r.billable_seconds != null ? Number(r.billable_seconds) : null,
    inTokens: r.in_tokens != null ? Number(r.in_tokens) : null,
    outTokens: r.out_tokens != null ? Number(r.out_tokens) : null,
    estCostUsd: r.est_cost_usd != null ? Number(r.est_cost_usd) : null,
    errorCode: r.error_code,
    metadata: r.metadata ?? {},
    createdAt: new Date(r.created_at).getTime(),
  };
}

function rowToConfigRollout(r: pg.QueryResultRow): ConfigRolloutJob {
  return {
    id: r.id,
    status: r.status,
    canaryFraction: Number(r.canary_fraction),
    target: r.target,
    override: r.override,
    replace: r.replace,
    appliedUserIds: r.applied_user_ids ?? [],
    cohortUserIds: r.cohort_user_ids ?? [],
    actorUserId: r.actor_user_id,
    createdAt: new Date(r.created_at).getTime(),
    updatedAt: new Date(r.updated_at).getTime(),
  };
}
