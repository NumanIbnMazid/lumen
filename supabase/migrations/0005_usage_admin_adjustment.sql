-- Admin-granted bonus allowance and usage reductions (append-only, auditable).
create table if not exists public.usage_admin_adjustment (
  id              uuid primary key default gen_random_uuid(),
  user_id         uuid not null references public.app_user (id) on delete cascade,
  period_start    timestamptz not null,
  period_end      timestamptz not null,
  direction       text not null check (direction in ('bonus', 'usage_reduction')),
  minutes         integer not null default 0 check (minutes >= 0),
  ai_credits      integer not null default 0 check (ai_credits >= 0),
  actor_user_id   uuid,
  created_at      timestamptz not null default now(),
  check (minutes > 0 or ai_credits > 0)
);

create index if not exists usage_admin_adjustment_user_period_idx
  on public.usage_admin_adjustment (user_id, period_start, period_end);

alter table public.usage_admin_adjustment enable row level security;

create policy usage_admin_adjustment_admin_read on public.usage_admin_adjustment
  for select using (public.is_admin());
