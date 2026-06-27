-- Payment ledger for admin finance reporting (sourced from Paddle webhooks + checkout sync).
create table if not exists public.billing_transaction (
  id                      uuid primary key default gen_random_uuid(),
  paddle_transaction_id   text unique,
  user_id                 uuid references public.app_user (id) on delete set null,
  paddle_customer_id      text,
  paddle_subscription_id  text,
  kind                    text not null check (kind in ('subscription_payment', 'one_time', 'refund')),
  status                  text not null check (status in ('completed', 'refunded', 'failed', 'pending')),
  plan_revision_id        text,
  plan_slug               text,
  plan_display_name       text,
  billing_interval        text check (billing_interval in ('month', 'year')),
  gross_amount_usd        numeric(12, 4) not null default 0,
  fee_amount_usd          numeric(12, 4) not null default 0,
  net_amount_usd          numeric(12, 4) not null default 0,
  discount_usd            numeric(12, 4) not null default 0,
  currency                text not null default 'USD',
  payment_gateway         text not null default 'paddle',
  payment_method_type     text,
  description             text,
  paddle_event_id         text,
  occurred_at             timestamptz not null,
  created_at              timestamptz not null default now()
);

create index if not exists billing_transaction_occurred_idx
  on public.billing_transaction (occurred_at desc);

create index if not exists billing_transaction_user_occurred_idx
  on public.billing_transaction (user_id, occurred_at desc);

create unique index if not exists billing_transaction_paddle_event_idx
  on public.billing_transaction (paddle_event_id)
  where paddle_event_id is not null;

alter table public.billing_transaction enable row level security;

create policy billing_transaction_admin_read on public.billing_transaction
  for select using (public.is_admin());
