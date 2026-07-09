-- LUM-0056: local acoustic-clustering cosine cutoff for the on-device speaker
-- engine. Distinct from speaker_threshold (a Speechmatics vendor-diarization
-- knob). Default 0.70 preserves current desktop behavior on deploy.
--
-- Per-user overrides live in public.app_config_override.override (jsonb), which
-- is inherently sparse, so no dedicated override column is needed here.

alter table public.app_config
  add column if not exists acoustic_match_threshold numeric(4, 2) default 0.70;

comment on column public.app_config.acoustic_match_threshold is
  'Admin global default: cosine cutoff for merging turns into the same on-device voice. Lower = fewer speakers (more merging); higher = more speakers (more splitting). Distinct from the vendor speaker_threshold. Null falls through to plan default (0.70).';
