-- Extend control plane for pricing alerts + monitor metadata + audit detail.

alter table public.pricing_alert
  add column if not exists unit text check (unit in ('hour', 'mtok_in', 'mtok_out')),
  add column if not exists reference_source text;

alter table public.app_config
  add column if not exists pricing_monitor jsonb not null default '{}'::jsonb;

-- Sync auth.users → app_user on signup (service role still writes billing rows).
create or replace function public.handle_new_auth_user()
returns trigger
language plpgsql
security definer
set search_path = public
as $$
begin
  insert into public.app_user (id, email, status)
  values (new.id, coalesce(new.email, new.id::text || '@users.local'), 'active')
  on conflict (id) do update set email = excluded.email;
  return new;
end;
$$;

drop trigger if exists on_auth_user_created on auth.users;
create trigger on_auth_user_created
  after insert on auth.users
  for each row execute function public.handle_new_auth_user();
