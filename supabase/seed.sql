-- Seed the launch plan ladder + provider rate cards.
-- Numbers mirror packages/billing-core/src/catalog.ts (DEFAULT_PLAN_REVISIONS,
-- SEED_RATE_CARDS). If you change one, change both (a test guards the shapes).

insert into public.pricing_plan (slug, name, is_public) values
  ('trial',   'Free trial', false),
  ('starter', 'Starter',    true),
  ('pro',     'Pro',        true),
  ('team',    'Team',       true)
on conflict (slug) do nothing;

-- Technical profiles + feature flags are stored as JSONB to match the
-- EffectiveManagedConfig / PlanFeatureFlags contracts.
insert into public.pricing_plan_revision
  (id, plan_slug, version, display_name, price_usd, billing_interval,
   included_minutes, ai_credits, overage_usd_per_hour, concurrency_limit,
   features, technical, is_public)
values
  ('rev_trial_1', 'trial', 1, 'Free trial', 0, 'month', 60, 200, 0, 1,
    '{"aiAssistant":true,"batchReprocess":false,"cloudSync":false,"export":true,"teamAdmin":false}',
    '{"region":{"value":"eu1","locked":true},"liveAccuracy":{"value":"standard","locked":true},"batchAccuracy":{"value":"standard","locked":false,"allowed":["standard","enhanced"]},"transcriptLatency":{"value":"speed","locked":true},"recapModel":"gpt-5-nano","chatModel":"gemini-2.5-flash-lite","maxSpeakers":6,"speakerThreshold":0.82}',
    false),
  ('rev_starter_1', 'starter', 1, 'Starter', 12, 'month', 480, 1500, 0.9, 1,
    '{"aiAssistant":true,"batchReprocess":false,"cloudSync":true,"export":true,"teamAdmin":false}',
    '{"region":{"value":"eu1","locked":true},"liveAccuracy":{"value":"standard","locked":true},"batchAccuracy":{"value":"standard","locked":false,"allowed":["standard","enhanced"]},"transcriptLatency":{"value":"balanced","locked":true},"recapModel":"gpt-5-nano","chatModel":"gemini-2.5-flash-lite","maxSpeakers":8,"speakerThreshold":0.82}',
    true),
  ('rev_pro_1', 'pro', 1, 'Pro', 29, 'month', 1200, 6000, 0.9, 2,
    '{"aiAssistant":true,"batchReprocess":true,"cloudSync":true,"export":true,"teamAdmin":false}',
    '{"region":{"value":"eu1","locked":true},"liveAccuracy":{"value":"enhanced","locked":false,"allowed":["standard","enhanced"]},"batchAccuracy":{"value":"enhanced","locked":false,"allowed":["standard","enhanced"]},"transcriptLatency":{"value":"accuracy","locked":false,"allowed":["speed","balanced","accuracy"]},"recapModel":"gpt-5-nano","chatModel":"gemini-2.5-flash-lite","maxSpeakers":12,"speakerThreshold":0.82}',
    true),
  ('rev_team_1', 'team', 1, 'Team', 79, 'month', 2400, 12000, 0.9, 5,
    '{"aiAssistant":true,"batchReprocess":true,"cloudSync":true,"export":true,"teamAdmin":true}',
    '{"region":{"value":"eu1","locked":true},"liveAccuracy":{"value":"enhanced","locked":false,"allowed":["standard","enhanced"]},"batchAccuracy":{"value":"enhanced","locked":false,"allowed":["standard","enhanced"]},"transcriptLatency":{"value":"accuracy","locked":false,"allowed":["speed","balanced","accuracy"]},"recapModel":"gpt-5-nano","chatModel":"gemini-2.5-flash-lite","maxSpeakers":20,"speakerThreshold":0.82}',
    true)
on conflict (id) do nothing;

insert into public.provider_rate_card (id, provider, sku, unit, unit_cost_usd, source) values
  ('rc_sm_rt_enh',   'speechmatics', 'rt_enhanced',                'hour',     0.56, 'pricing-page'),
  ('rc_sm_rt_std',   'speechmatics', 'rt_standard',                'hour',     0.24, 'pricing-page'),
  ('rc_sm_b_enh',    'speechmatics', 'batch_enhanced',             'hour',     0.40, 'pricing-page'),
  ('rc_sm_b_std',    'speechmatics', 'batch_standard',             'hour',     0.24, 'pricing-page'),
  ('rc_aai_nano_in', 'assemblyai',   'llm:gpt-5-nano',             'mtok_in',  0.05, 'pricing-page'),
  ('rc_aai_nano_out','assemblyai',   'llm:gpt-5-nano',             'mtok_out', 0.40, 'pricing-page'),
  ('rc_aai_flash_in','assemblyai',   'llm:gemini-2.5-flash-lite',  'mtok_in',  0.10, 'pricing-page'),
  ('rc_aai_flash_out','assemblyai',  'llm:gemini-2.5-flash-lite',  'mtok_out', 0.40, 'pricing-page')
on conflict (id) do nothing;

insert into public.app_config (id, recap_model, chat_model, max_speakers, speaker_threshold, acoustic_match_threshold, speaker_identity_source)
values (1, 'gpt-5-nano', 'gemini-2.5-flash-lite', 12, 0.82, 0.45, 'vendor')
on conflict (id) do nothing;
