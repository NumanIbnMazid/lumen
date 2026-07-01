-- Portal invoice snapshots + per-SKU usage breakdown on vendor billing rows.

alter table public.vendor_billing_snapshot
  drop constraint if exists vendor_billing_snapshot_source_check;

alter table public.vendor_billing_snapshot
  add constraint vendor_billing_snapshot_source_check
  check (source in ('speechmatics_api', 'manual', 'speechmatics_portal'));

alter table public.vendor_billing_snapshot
  add column if not exists usage_breakdown jsonb;
