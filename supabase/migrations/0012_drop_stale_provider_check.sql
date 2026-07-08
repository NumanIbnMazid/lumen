-- Drop the stale provider CHECK (provider in ('speechmatics','assemblyai')) that
-- predates the multi-vendor registry (LUM-0061/0062). Vendor routing now resolves
-- stt.live/batch to soniox, elevenlabs, gladia, etc., and the provider value is
-- app-controlled from the vendor registry — the hardcoded CHECK only rejected
-- valid rows and 500'd live sessions the moment a non-Speechmatics vendor was
-- routable (the api_call_log insert is on the request path).
alter table public.api_call_log drop constraint if exists api_call_log_provider_check;
alter table public.provider_rate_card drop constraint if exists provider_rate_card_provider_check;
alter table public.vendor_billing_snapshot drop constraint if exists vendor_billing_snapshot_provider_check;
