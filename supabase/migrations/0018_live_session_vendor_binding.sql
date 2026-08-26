-- Bind each active live session to the processor that issued its first grant.
-- Reconnects read this server-owned value and cannot switch subprocessors by
-- asserting a different in-policy vendor.
alter table public.live_session
  add column if not exists vendor_id text,
  add column if not exists generation_id uuid;

comment on column public.live_session.vendor_id is
  'Server-bound live processor selected before the first grant is returned; immutable until the session closes.';

comment on column public.live_session.generation_id is
  'Opaque active-lifecycle identity; close/reopen changes it so stale mint requests cannot finalize or close a newer session.';
