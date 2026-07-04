-- Live STT session accounting for per-plan concurrency enforcement.
create table if not exists public.live_session (
  user_id    uuid not null references public.app_user (id) on delete cascade,
  session_id text not null,
  opened_at  timestamptz not null default now(),
  closed_at  timestamptz,
  primary key (user_id, session_id)
);

create index if not exists live_session_active_user_idx
  on public.live_session (user_id, opened_at desc)
  where closed_at is null;

alter table public.live_session enable row level security;

drop policy if exists live_session_admin_read on public.live_session;
create policy live_session_admin_read on public.live_session
  for select using (public.is_admin());

-- The signed /me/config API is the client-facing config path. Direct reads stay admin-only.
alter table public.app_config enable row level security;

drop policy if exists app_config_admin_read on public.app_config;
create policy app_config_admin_read on public.app_config
  for select using (public.is_admin());

alter table public.app_config
  add column if not exists post_meeting_batch_enabled boolean;

comment on column public.app_config.post_meeting_batch_enabled is
  'Admin global override: run automatic post-meeting batch transcription. Null falls through to plan default (currently false).';
