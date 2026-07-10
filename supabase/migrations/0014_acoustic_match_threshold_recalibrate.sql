-- LUM-0071/0073: recalibrate the on-device acoustic match floor 0.70 -> 0.45.
--
-- The 0.70 default in 0013 was tuned for the old CAM++ embedder. After the swap
-- to WeSpeaker ResNet34-LM (LUM-0067) same-speaker cosine sits ~0.45-0.55, so
-- 0.70 gated the ENTIRE acoustic layer off on real audio: a voice never
-- re-matched itself, recognition never fired, and every session fell back to
-- vendor labels. Field verification 2026-07-11: at 0.45 an enrolled voice was
-- recognized cross-session, vendor-agnostically, at cosine 0.969. The DER
-- bakeoff (LUM-0056) measured the label-free optimum at ~0.45-0.50.
--
-- Lower the column default for fresh installs, and re-point existing rows that
-- are STILL at the old 0.70 default (a plain equality guard so any admin who
-- deliberately tuned a different value is left untouched).

alter table public.app_config
  alter column acoustic_match_threshold set default 0.45;

update public.app_config
  set acoustic_match_threshold = 0.45
  where acoustic_match_threshold = 0.70;

comment on column public.app_config.acoustic_match_threshold is
  'Admin global default: cosine cutoff for merging turns into the same on-device voice. Lower = fewer speakers (more merging); higher = more speakers (more splitting). Distinct from the vendor speaker_threshold. Calibrated for WeSpeaker ResNet34-LM (~0.45). Null falls through to plan default (0.45).';
