-- LUM-0075: promote the on-device acoustic engine to the speaker-identity
-- default after the LUM-0074 real-vendor DER gate passed. Existing rows set to
-- `vendor` came from the guarded pre-gate default; the dashboard can restore
-- that value immediately if a deployment needs to roll back.

alter table public.app_config
  alter column speaker_identity_source set default 'local';

update public.app_config
set speaker_identity_source = 'local',
    updated_at = now()
where id = 1
  and speaker_identity_source = 'vendor';

comment on column public.app_config.speaker_identity_source is
  'Global default: local = DER-gated on-device acoustic identity (recommended); vendor = raw cloud ASR diarization labels (rollback). Per-plan/user overrides ride the technical profile.';
