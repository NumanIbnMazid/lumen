-- Lumen cloud control plane — initial schema.
--
-- Source of truth for accounts, billing, entitlements, managed config, usage
-- metering, and provider rate cards. Meeting/transcript data continues to sync
-- via the existing Turso path until a later consolidation phase.
--
-- Security model:
--   * apps/api connects with the Supabase SERVICE ROLE (bypasses RLS) and is
--     the only component that writes billing/usage rows. It authenticates the
--     end user first and scopes every query by user_id.
--   * RLS below is defense-in-depth for any direct (anon/auth) client access:
--     users may read only their own rows; pricing is public-readable; rate
--     cards and audit log are admin/service only.
--   * Vendor API keys are NEVER stored here. They live in the API's secret
--     store / environment.

create extension if not exists "pgcrypto";

-- Helper: is the current JWT an admin? (app_metadata.role = 'admin')
create or replace function public.is_admin() returns boolean
  language sql stable as $$
  select coalesce(
    (current_setting('request.jwt.claims', true)::jsonb -> 'app_metadata' ->> 'role') = 'admin',
    false
  );
$$;

-- ── Identity ───────────────────────────────────────────────────────────
create table if not exists public.app_user (
  id          uuid primary key references auth.users (id) on delete cascade,
  email       text not null,
  status      text not null default 'active' check (status in ('active', 'suspended', 'deleted')),
  created_at  timestamptz not null default now()
);

create table if not exists public.organization (
  id          uuid primary key default gen_random_uuid(),
  name        text not null,
  owner_id    uuid not null references public.app_user (id) on delete cascade,
  created_at  timestamptz not null default now()
);

create table if not exists public.org_membership (
  org_id      uuid not null references public.organization (id) on delete cascade,
  user_id     uuid not null references public.app_user (id) on delete cascade,
  role        text not null check (role in ('owner', 'admin', 'member')),
  created_at  timestamptz not null default now(),
  primary key (org_id, user_id)
);

create table if not exists public.device (
  id           uuid primary key default gen_random_uuid(),
  user_id      uuid not null references public.app_user (id) on delete cascade,
  fingerprint  text not null,
  last_seen    timestamptz not null default now(),
  created_at   timestamptz not null default now(),
  unique (user_id, fingerprint)
);

-- ── Plans (immutable revisions) ──────────────────────────────────────────
create table if not exists public.pricing_plan (
  slug        text primary key,
  name        text not null,
  is_public   boolean not null default true,
  created_at  timestamptz not null default now()
);

create table if not exists public.pricing_plan_revision (
  id                   text primary key,
  plan_slug            text not null references public.pricing_plan (slug) on delete cascade,
  version              integer not null,
  display_name         text not null,
  price_usd            numeric(10, 2) not null check (price_usd >= 0),
  billing_interval     text not null check (billing_interval in ('month', 'year')),
  included_minutes     integer not null check (included_minutes >= 0),
  ai_credits           integer not null check (ai_credits >= 0),
  overage_usd_per_hour numeric(10, 4) not null default 0 check (overage_usd_per_hour >= 0),
  concurrency_limit    integer not null check (concurrency_limit > 0),
  features             jsonb not null,
  technical            jsonb not null,
  effective_from       timestamptz not null default now(),
  is_public            boolean not null default true,
  created_at           timestamptz not null default now(),
  unique (plan_slug, version)
);

-- ── Subscriptions / trial ────────────────────────────────────────────────
create table if not exists public.subscription (
  id                     text primary key,
  user_id                uuid not null references public.app_user (id) on delete cascade,
  org_id                 uuid references public.organization (id) on delete set null,
  paddle_subscription_id text unique,
  status                 text not null check (status in ('trialing', 'active', 'past_due', 'canceled')),
  plan_revision_id       text not null references public.pricing_plan_revision (id),
  current_period_end     timestamptz not null,
  created_at             timestamptz not null default now(),
  canceled_at            timestamptz
);
create index if not exists subscription_user_idx on public.subscription (user_id);

create table if not exists public.trial_grant (
  id                 text primary key,
  user_id            uuid not null unique references public.app_user (id) on delete cascade,
  minutes            integer not null check (minutes >= 0),
  ai_credits         integer not null check (ai_credits >= 0),
  device_fingerprint text not null,
  claimed_at         timestamptz not null default now()
);
-- One trial per device, enforced across users to blunt multi-account abuse.
create unique index if not exists trial_grant_device_idx on public.trial_grant (device_fingerprint);

-- ── Usage metering (append-only) ─────────────────────────────────────────
create table if not exists public.usage_event (
  id              uuid primary key default gen_random_uuid(),
  user_id         uuid not null references public.app_user (id) on delete cascade,
  client_event_id uuid not null,
  kind            text not null check (kind in (
                    'stt.stream.tick', 'stt.batch.complete', 'recap.complete', 'chat.complete')),
  meeting_id      text,
  billable_seconds integer check (billable_seconds >= 0),
  in_tokens       integer check (in_tokens >= 0),
  out_tokens      integer check (out_tokens >= 0),
  est_cost_usd    numeric(12, 6) not null default 0,
  created_at      timestamptz not null default now(),
  unique (user_id, client_event_id) -- idempotent ingest
);
create index if not exists usage_event_user_time_idx on public.usage_event (user_id, created_at);

create table if not exists public.usage_rollup (
  user_id         uuid not null references public.app_user (id) on delete cascade,
  period_start    timestamptz not null,
  period_end      timestamptz not null,
  minutes_used    integer not null default 0,
  ai_credits_used integer not null default 0,
  primary key (user_id, period_start)
);

-- ── Managed config ───────────────────────────────────────────────────────
create table if not exists public.app_config (
  id               smallint primary key default 1 check (id = 1), -- singleton
  recap_model      text,
  chat_model       text,
  max_speakers     integer,
  speaker_threshold numeric(4, 2),
  updated_at       timestamptz not null default now()
);

create table if not exists public.app_config_override (
  user_id    uuid primary key references public.app_user (id) on delete cascade,
  override   jsonb not null,
  updated_at timestamptz not null default now()
);

-- ── Provider rate cards + drift alerts ────────────────────────────────────
create table if not exists public.provider_rate_card (
  id             text primary key,
  provider       text not null check (provider in ('speechmatics', 'assemblyai')),
  sku            text not null,
  unit           text not null check (unit in ('hour', 'mtok_in', 'mtok_out')),
  unit_cost_usd  numeric(12, 6) not null check (unit_cost_usd >= 0),
  effective_from timestamptz not null default now(),
  source         text not null,
  verified_at    timestamptz not null default now()
);

create table if not exists public.pricing_alert (
  id                      text primary key,
  provider                text not null,
  sku                     text not null,
  previous_unit_cost_usd  numeric(12, 6) not null,
  observed_unit_cost_usd  numeric(12, 6) not null,
  delta_fraction          numeric(8, 4) not null,
  status                  text not null default 'pending' check (status in ('pending', 'approved', 'dismissed')),
  detected_at             timestamptz not null default now()
);

-- ── Audit + webhook idempotency ──────────────────────────────────────────
create table if not exists public.audit_log (
  id             bigint generated always as identity primary key,
  actor_user_id  uuid,
  action         text not null,
  target         text,
  detail         jsonb,
  created_at     timestamptz not null default now()
);

create table if not exists public.webhook_event (
  event_id     text primary key,
  processed_at timestamptz not null default now()
);

-- ── Row Level Security ────────────────────────────────────────────────────
alter table public.app_user             enable row level security;
alter table public.organization         enable row level security;
alter table public.org_membership       enable row level security;
alter table public.device               enable row level security;
alter table public.subscription         enable row level security;
alter table public.trial_grant          enable row level security;
alter table public.usage_event          enable row level security;
alter table public.usage_rollup         enable row level security;
alter table public.app_config_override  enable row level security;
alter table public.pricing_plan         enable row level security;
alter table public.pricing_plan_revision enable row level security;
alter table public.provider_rate_card   enable row level security;
alter table public.pricing_alert        enable row level security;
alter table public.audit_log            enable row level security;

-- Owner-or-admin read on tenant data.
create policy app_user_self_read on public.app_user
  for select using (id = auth.uid() or public.is_admin());
create policy device_self_read on public.device
  for select using (user_id = auth.uid() or public.is_admin());
create policy subscription_self_read on public.subscription
  for select using (user_id = auth.uid() or public.is_admin());
create policy trial_self_read on public.trial_grant
  for select using (user_id = auth.uid() or public.is_admin());
create policy usage_event_self_read on public.usage_event
  for select using (user_id = auth.uid() or public.is_admin());
create policy usage_rollup_self_read on public.usage_rollup
  for select using (user_id = auth.uid() or public.is_admin());
create policy config_override_self_read on public.app_config_override
  for select using (user_id = auth.uid() or public.is_admin());
create policy membership_self_read on public.org_membership
  for select using (user_id = auth.uid() or public.is_admin());
create policy org_member_read on public.organization
  for select using (
    owner_id = auth.uid() or public.is_admin()
    or exists (select 1 from public.org_membership m where m.org_id = id and m.user_id = auth.uid())
  );

-- Public plan catalogue is readable by anyone; rate cards/alerts/audit admin-only.
create policy plan_public_read on public.pricing_plan
  for select using (is_public or public.is_admin());
create policy plan_revision_public_read on public.pricing_plan_revision
  for select using (is_public or public.is_admin());
create policy rate_card_admin_read on public.provider_rate_card
  for select using (public.is_admin());
create policy pricing_alert_admin_read on public.pricing_alert
  for select using (public.is_admin());
create policy audit_admin_read on public.audit_log
  for select using (public.is_admin());

-- NOTE: no INSERT/UPDATE/DELETE policies are defined for anon/auth roles. All
-- writes flow through apps/api using the service role, which bypasses RLS.
