import type { VendorUsagePeriodMode, VendorUsagePeriodQuery } from '@lumen/shared-contracts';

export type VendorUsageQueryParams = VendorUsagePeriodQuery;

export const VENDOR_PERIOD_OPTIONS: Array<{
  mode: VendorUsagePeriodMode;
  label: string;
  shortHint: string;
}> = [
  {
    mode: 'calendar_mtd',
    label: 'This month',
    shortHint: 'Current UTC calendar month',
  },
  {
    mode: 'calendar_last_month',
    label: 'Last month',
    shortHint: 'Previous full UTC calendar month',
  },
  {
    mode: 'speechmatics_prior_invoice',
    label: 'Speechmatics — prior invoice',
    shortHint: 'Portal row due on the 1st (prior-month usage)',
  },
  {
    mode: 'speechmatics_accruing',
    label: 'Speechmatics — accruing',
    shortHint: 'Portal row building toward next invoice',
  },
  {
    mode: 'custom',
    label: 'Custom range',
    shortHint: 'Pick UTC start and end dates',
  },
];

export function vendorUsageQueryString(params: VendorUsageQueryParams): string {
  const q = new URLSearchParams();
  if (params.period) q.set('period', params.period);
  if (params.from !== undefined) q.set('from', String(params.from));
  if (params.to !== undefined) q.set('to', String(params.to));
  const suffix = q.toString();
  return suffix ? `?${suffix}` : '';
}

/** Convert `<input type="date">` value (YYYY-MM-DD) to UTC midnight epoch. */
export function utcDateInputToEpoch(date: string): number {
  const parts = date.split('-').map((x) => Number.parseInt(x, 10));
  const y = parts[0] ?? 1970;
  const m = parts[1] ?? 1;
  const d = parts[2] ?? 1;
  return Date.UTC(y, m - 1, d);
}

export function epochToUtcDateInput(ms: number): string {
  const d = new Date(ms);
  const y = d.getUTCFullYear();
  const m = String(d.getUTCMonth() + 1).padStart(2, '0');
  const day = String(d.getUTCDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

/** Default custom range: last 30 UTC days ending today. */
export function defaultCustomRange(): { from: number; to: number } {
  const to = Date.UTC(
    new Date().getUTCFullYear(),
    new Date().getUTCMonth(),
    new Date().getUTCDate() + 1
  );
  return { from: to - 30 * 86_400_000, to };
}
