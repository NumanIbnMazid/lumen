-- Phase 2: vendor billing snapshots + managed config rollout jobs.

create table if not exists public.vendor_billing_snapshot (
  id               text primary key,
  provider         text not null check (provider in ('speechmatics', 'assemblyai')),
  period_start     timestamptz not null,
  period_end       timestamptz not null,
  billable_seconds integer check (billable_seconds >= 0),
  in_tokens        integer check (in_tokens >= 0),
  out_tokens       integer check (out_tokens >= 0),
  reported_cost_usd numeric(12, 6) check (reported_cost_usd >= 0),
  source           text not null check (source in ('speechmatics_api', 'manual')),
  fetched_at       timestamptz not null default now()
);
create index if not exists vendor_billing_snapshot_provider_period_idx
  on public.vendor_billing_snapshot (provider, period_start desc);

create table if not exists public.config_rollout (
  id               text primary key,
  status           text not null check (status in ('draft', 'canary', 'rolling', 'complete', 'cancelled')),
  canary_fraction  numeric(5, 4) not null default 0 check (canary_fraction >= 0 and canary_fraction <= 1),
  target           jsonb not null,
  override         jsonb not null,
  replace          boolean not null default false,
  applied_user_ids jsonb not null default '[]',
  cohort_user_ids  jsonb not null default '[]',
  actor_user_id    uuid references public.app_user (id) on delete set null,
  created_at       timestamptz not null default now(),
  updated_at       timestamptz not null default now()
);
create index if not exists config_rollout_status_idx on public.config_rollout (status, updated_at desc);

alter table public.vendor_billing_snapshot enable row level security;
alter table public.config_rollout enable row level security;
