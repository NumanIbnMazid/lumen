-- Server-owned routing-policy revision for optimistic concurrency control.
--
-- The policy JSON can be malformed (the repair flow must still be able to
-- replace it), so its embedded `version` cannot be the only compare-and-set
-- token. Keep a bounded storage revision beside the raw document instead.

-- Preserve the revision of legacy valid documents only while introducing the
-- column. A rerun must not silently reconcile a later out-of-band JSON edit
-- into the server-owned CAS revision.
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
      add column routing_policy_version bigint;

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

update public.app_config
set routing_policy_version = 0
where routing_policy_version is null
   or routing_policy_version < 0
   or routing_policy_version > 9007199254740991;

alter table public.app_config
  alter column routing_policy_version set default 0,
  alter column routing_policy_version set not null;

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

comment on column public.app_config.routing_policy_version is
  'Server-owned routing policy CAS revision; authoritative even when routing_policy JSON is invalid.';
