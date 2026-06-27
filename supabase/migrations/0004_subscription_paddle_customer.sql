-- Paddle customer id for portal sessions and saved payment methods.
alter table public.subscription
  add column if not exists paddle_customer_id text;

comment on column public.subscription.paddle_customer_id is
  'Paddle Billing customer id (ctm_…) from subscription webhooks.';
