-- LUM-0075: server-tunable source of speaker identity for the on-device engine.
-- `vendor` (default) attributes transcript text to the cloud ASR vendor's
-- diarization labels; `local` attributes to the on-device acoustic pipeline
-- (pyannote-seg + ResNet34), making identity vendor-independent. Kept at
-- `vendor` until the DER gate (LUM-0074) clears local-first per plan; the desktop
-- already consumes this field (falls back to vendor when absent).

alter table public.app_config
  add column if not exists speaker_identity_source text not null default 'vendor'
  check (speaker_identity_source in ('vendor', 'local'));

comment on column public.app_config.speaker_identity_source is
  'Global default: source of speaker identity. vendor = cloud ASR diarization labels; local = on-device acoustic pipeline (vendor-independent). Per-plan/user overrides ride the technical profile. Flip to local only after the DER gate (LUM-0074).';
