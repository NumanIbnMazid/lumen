-- Structured API call logs for operator debugging + usage event metadata.

create table if not exists public.api_call_log (
  id               text primary key,
  request_id       text not null,
  user_id          uuid references public.app_user (id) on delete set null,
  user_email       text,
  provider         text not null check (provider in ('speechmatics', 'assemblyai')),
  operation        text not null,
  channel          text,
  meeting_id       text,
  session_id       text,
  status           text not null check (status in ('ok', 'error', 'blocked')),
  http_status      integer,
  duration_ms      integer not null check (duration_ms >= 0),
  billable_seconds integer check (billable_seconds >= 0),
  in_tokens        integer check (in_tokens >= 0),
  out_tokens       integer check (out_tokens >= 0),
  est_cost_usd     numeric(12, 6) check (est_cost_usd >= 0),
  error_code       text,
  metadata         jsonb not null default '{}',
  created_at       timestamptz not null default now()
);

create index if not exists api_call_log_created_at_idx
  on public.api_call_log (created_at desc);

create index if not exists api_call_log_user_time_idx
  on public.api_call_log (user_id, created_at desc);

create index if not exists api_call_log_provider_op_idx
  on public.api_call_log (provider, operation, created_at desc);

alter table public.api_call_log enable row level security;

alter table public.usage_event
  add column if not exists metadata jsonb;
