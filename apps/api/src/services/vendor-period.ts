import type {
  ResolvedVendorUsagePeriod,
  VendorUsagePeriodMode,
  VendorUsagePeriodQuery,
} from '@lumen/shared-contracts';
import { VendorUsagePeriodQuery as VendorUsagePeriodQuerySchema } from '@lumen/shared-contracts';

const MS_DAY = 86_400_000;
const MAX_CUSTOM_RANGE_MS = 366 * MS_DAY;

export function startOfUtcMonth(ms: number): number {
  const d = new Date(ms);
  return Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), 1);
}

export function endOfUtcMonth(ms: number): number {
  const d = new Date(ms);
  return Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + 1, 1);
}

function formatUtcRange(start: number, end: number): string {
  const fmt = (ms: number) =>
    new Date(ms).toLocaleDateString('en-GB', {
      timeZone: 'UTC',
      day: 'numeric',
      month: 'short',
      year: 'numeric',
    });
  return `${fmt(start)} – ${fmt(end)} UTC`;
}

function monthNameUtc(ms: number): string {
  return new Date(ms).toLocaleDateString('en-GB', {
    timeZone: 'UTC',
    month: 'long',
    year: 'numeric',
  });
}

function resolveCalendarMtd(
  nowMs: number
): Pick<ResolvedVendorUsagePeriod, 'periodStart' | 'periodEnd'> {
  return { periodStart: startOfUtcMonth(nowMs), periodEnd: endOfUtcMonth(nowMs) };
}

function resolveCalendarLastMonth(
  nowMs: number
): Pick<ResolvedVendorUsagePeriod, 'periodStart' | 'periodEnd'> {
  const thisMonthStart = startOfUtcMonth(nowMs);
  return {
    periodStart: startOfUtcMonth(thisMonthStart - MS_DAY),
    periodEnd: thisMonthStart,
  };
}

export function resolveVendorUsagePeriod(
  query: VendorUsagePeriodQuery,
  nowMs: number
): ResolvedVendorUsagePeriod {
  const mode: VendorUsagePeriodMode = query.period ?? 'calendar_mtd';

  if (mode === 'custom') {
    if (query.from === undefined || query.to === undefined) {
      throw new Error('invalid_period');
    }
    const periodStart = query.from;
    const periodEnd = query.to;
    if (periodEnd - periodStart > MAX_CUSTOM_RANGE_MS) {
      throw new Error('custom_range_too_long');
    }
    return {
      mode,
      periodStart,
      periodEnd,
      label: `Custom · ${formatUtcRange(periodStart, periodEnd)}`,
      description: 'Internal ledger and snapshots filtered to your selected UTC range.',
      speechmaticsPortalHint:
        'Pick Speechmatics portal row dates that match this range when reconciling manually.',
    };
  }

  if (mode === 'calendar_last_month') {
    const { periodStart, periodEnd } = resolveCalendarLastMonth(nowMs);
    return {
      mode,
      periodStart,
      periodEnd,
      label: `Last month · ${monthNameUtc(periodStart)}`,
      description: `Full prior UTC calendar month (${formatUtcRange(periodStart, periodEnd)}).`,
      speechmaticsPortalHint:
        'On Speechmatics Pro, this usually aligns with the portal row that becomes due on the 1st of the current month.',
    };
  }

  if (mode === 'speechmatics_prior_invoice') {
    const { periodStart, periodEnd } = resolveCalendarLastMonth(nowMs);
    return {
      mode,
      periodStart,
      periodEnd,
      label: `Speechmatics prior invoice · ${formatUtcRange(periodStart, periodEnd)}`,
      description:
        'Usage window for the invoice Speechmatics typically marks “due” on the 1st of this month (prior-month usage).',
      speechmaticsPortalHint:
        'Match the portal row ending on the 1st of the current UTC month (e.g. 1 Jun – 1 Jul when viewing in July).',
    };
  }

  if (mode === 'speechmatics_accruing') {
    const { periodStart, periodEnd } = resolveCalendarMtd(nowMs);
    return {
      mode,
      periodStart,
      periodEnd,
      label: `Speechmatics accruing · ${formatUtcRange(periodStart, periodEnd)}`,
      description:
        'Usage accumulating for the next Speechmatics invoice (portal row ending on the 1st of next month).',
      speechmaticsPortalHint:
        'Match the portal “due $0” accruing row for the current month (e.g. 1 Jul – 1 Aug while in July).',
    };
  }

  const { periodStart, periodEnd } = resolveCalendarMtd(nowMs);
  return {
    mode: 'calendar_mtd',
    periodStart,
    periodEnd,
    label: `This month (MTD) · ${monthNameUtc(periodStart)}`,
    description: `Current UTC calendar month to date (${formatUtcRange(periodStart, periodEnd)}).`,
    speechmaticsPortalHint:
      'Same date window as Speechmatics “accruing” when billing periods follow calendar months.',
  };
}

export function parseVendorUsagePeriodQuery(args: {
  period?: string;
  fromMs: number | null;
  toMs: number | null;
}): VendorUsagePeriodQuery {
  const periodRaw = args.period?.trim();
  const mode =
    periodRaw &&
    (
      [
        'calendar_mtd',
        'calendar_last_month',
        'speechmatics_prior_invoice',
        'speechmatics_accruing',
        'custom',
      ] as const
    ).includes(periodRaw as VendorUsagePeriodMode)
      ? (periodRaw as VendorUsagePeriodMode)
      : undefined;

  const query: VendorUsagePeriodQuery = {
    ...(mode ? { period: mode } : {}),
    ...(args.fromMs !== null ? { from: args.fromMs } : {}),
    ...(args.toMs !== null ? { to: args.toMs } : {}),
  };

  const parsed = VendorUsagePeriodQuerySchema.safeParse(query);
  if (!parsed.success) {
    throw new Error('invalid_period');
  }
  return parsed.data;
}

/** Snapshots whose billing window overlaps the selected period. */
export function snapshotOverlapsPeriod(
  snapshot: { periodStart: number; periodEnd: number },
  periodStart: number,
  periodEnd: number
): boolean {
  return snapshot.periodStart < periodEnd && snapshot.periodEnd > periodStart;
}
