-- LUM-0110: dashboard-managed cadence between overlapping local acoustic
-- diarization windows. Four seconds was selected by labelled high-card replay:
-- it preserves a handoff in two 8-second contexts without starving the worker.
alter table public.app_config
  add column if not exists local_context_advance_ms integer;

do $$
begin
  if not exists (
    select 1
    from pg_constraint
    where conname = 'app_config_local_context_advance_ms_range'
      and conrelid = 'public.app_config'::regclass
  ) then
    alter table public.app_config
      add constraint app_config_local_context_advance_ms_range
      check (
        local_context_advance_ms is null
        or local_context_advance_ms between 2000 and 8000
      );
  end if;
end $$;

comment on column public.app_config.local_context_advance_ms is
  'Dashboard-managed advance in ms between 8s local speaker contexts (2000-8000; recommended 4000).';
