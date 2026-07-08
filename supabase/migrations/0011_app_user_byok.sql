-- Per-user bring-your-own-key permission (LUM-0062). Admin-granted from the
-- dashboard; default false so every user is fully managed unless enabled. Rides
-- in the ed25519-signed entitlement so it cannot be self-granted.
alter table public.app_user
  add column if not exists byok_enabled boolean not null default false;

comment on column public.app_user.byok_enabled is
  'Admin-granted permission to use bring-your-own-key (own vendor keys) mode. Default false = managed.';
