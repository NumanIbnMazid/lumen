-- Map each plan revision to a Paddle Billing price id for checkout.

alter table public.pricing_plan_revision
  add column if not exists paddle_price_id text;

comment on column public.pricing_plan_revision.paddle_price_id is
  'Paddle Billing price id (pri_…) used at checkout for this revision.';
