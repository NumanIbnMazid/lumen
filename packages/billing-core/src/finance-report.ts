import type {
  BillingTransaction,
  RevenueMonthBreakdownRow,
  RevenuePlanBreakdownRow,
  RevenueUsageSupportSummary,
  Subscription,
  TrialGrant,
  UsageAdminAdjustment,
} from '@lumen/shared-contracts';
import { PADDLE_FEE, paymentFeeUsd } from './margin.js';

export interface BuildRevenueReportInput {
  fromMs: number;
  toMs: number;
  transactions: readonly BillingTransaction[];
  subscriptions: readonly Subscription[];
  trials: readonly TrialGrant[];
  usageAdjustments: readonly UsageAdminAdjustment[];
  planByRevisionId: ReadonlyMap<string, PlanPriceMeta>;
}

export interface RevenueReportComputed {
  grossRevenueUsd: number;
  netRevenueUsd: number;
  feesUsd: number;
  refundsUsd: number;
  transactionCount: number;
  completedCount: number;
  refundedCount: number;
  failedCount: number;
  trialGrantsInPeriod: number;
  activeSubscribersAtEnd: number;
  mrrUsd: number;
  byPlan: RevenuePlanBreakdownRow[];
  byMonth: RevenueMonthBreakdownRow[];
  usageSupport: RevenueUsageSupportSummary;
}

function inRange(ms: number, fromMs: number, toMs: number): boolean {
  return ms >= fromMs && ms < toMs;
}

function monthKey(ms: number): string {
  const d = new Date(ms);
  const y = d.getUTCFullYear();
  const m = String(d.getUTCMonth() + 1).padStart(2, '0');
  return `${y}-${m}`;
}

function isBillableActive(status: Subscription['status']): boolean {
  return status === 'active' || status === 'trialing';
}

/** Aggregate ledger rows + support adjustments into an admin revenue report. */
export function buildRevenueReport(input: BuildRevenueReportInput): RevenueReportComputed {
  const { fromMs, toMs } = input;
  const inPeriod = input.transactions.filter((t) => inRange(t.occurredAt, fromMs, toMs));

  let grossRevenueUsd = 0;
  let netRevenueUsd = 0;
  let feesUsd = 0;
  let refundsUsd = 0;
  let completedCount = 0;
  let refundedCount = 0;
  let failedCount = 0;

  const planMap = new Map<string, RevenuePlanBreakdownRow>();
  const monthMap = new Map<string, RevenueMonthBreakdownRow>();

  for (const t of inPeriod) {
    if (t.status === 'failed') {
      failedCount += 1;
      continue;
    }
    if (t.status === 'refunded' || t.kind === 'refund') {
      refundedCount += 1;
      refundsUsd += Math.abs(t.grossAmountUsd);
    }
    if (t.status === 'completed') {
      completedCount += 1;
      grossRevenueUsd += t.grossAmountUsd;
      netRevenueUsd += t.netAmountUsd;
      feesUsd += t.feeAmountUsd;
    }

    const planKey = t.planRevisionId ?? t.planSlug ?? 'unknown';
    const planMeta = t.planRevisionId ? input.planByRevisionId.get(t.planRevisionId) : undefined;
    const planSlug = t.planSlug ?? planMeta?.slug ?? 'unknown';
    const planDisplayName = t.planDisplayName ?? planMeta?.displayName ?? planSlug;

    const planRow = planMap.get(planKey) ?? {
      planSlug,
      planDisplayName,
      transactionCount: 0,
      grossRevenueUsd: 0,
      netRevenueUsd: 0,
      feesUsd: 0,
      refundsUsd: 0,
    };
    planRow.transactionCount += 1;
    if (t.status === 'completed') {
      planRow.grossRevenueUsd += t.grossAmountUsd;
      planRow.netRevenueUsd += t.netAmountUsd;
      planRow.feesUsd += t.feeAmountUsd;
    }
    if (t.status === 'refunded' || t.kind === 'refund') {
      planRow.refundsUsd += Math.abs(t.grossAmountUsd);
    }
    planMap.set(planKey, planRow);

    const mk = monthKey(t.occurredAt);
    const monthRow = monthMap.get(mk) ?? {
      month: mk,
      grossRevenueUsd: 0,
      netRevenueUsd: 0,
      feesUsd: 0,
      refundsUsd: 0,
      transactionCount: 0,
    };
    monthRow.transactionCount += 1;
    if (t.status === 'completed') {
      monthRow.grossRevenueUsd += t.grossAmountUsd;
      monthRow.netRevenueUsd += t.netAmountUsd;
      monthRow.feesUsd += t.feeAmountUsd;
    }
    if (t.status === 'refunded' || t.kind === 'refund') {
      monthRow.refundsUsd += Math.abs(t.grossAmountUsd);
    }
    monthMap.set(mk, monthRow);
  }

  const trialGrantsInPeriod = input.trials.filter((t) => inRange(t.claimedAt, fromMs, toMs)).length;

  const activeSubscribersAtEnd = input.subscriptions.filter(
    (s) => isBillableActive(s.status) && s.createdAt < toMs
  ).length;

  const mrrUsd = computeMrrUsd(input.subscriptions, input.planByRevisionId, toMs);

  const adjustmentsInPeriod = input.usageAdjustments.filter((a) =>
    inRange(a.createdAt, fromMs, toMs)
  );
  const usageSupport: RevenueUsageSupportSummary = {
    adjustmentCount: adjustmentsInPeriod.length,
    bonusMinutesGranted: 0,
    bonusAiCreditsGranted: 0,
    usageMinutesReduced: 0,
    usageAiCreditsReduced: 0,
  };
  for (const a of adjustmentsInPeriod) {
    if (a.direction === 'bonus') {
      usageSupport.bonusMinutesGranted += a.minutes;
      usageSupport.bonusAiCreditsGranted += a.aiCredits;
    } else {
      usageSupport.usageMinutesReduced += a.minutes;
      usageSupport.usageAiCreditsReduced += a.aiCredits;
    }
  }

  return {
    grossRevenueUsd,
    netRevenueUsd,
    feesUsd,
    refundsUsd,
    transactionCount: inPeriod.length,
    completedCount,
    refundedCount,
    failedCount,
    trialGrantsInPeriod,
    activeSubscribersAtEnd,
    mrrUsd,
    byPlan: [...planMap.values()].sort((a, b) => b.grossRevenueUsd - a.grossRevenueUsd),
    byMonth: [...monthMap.values()].sort((a, b) => a.month.localeCompare(b.month)),
    usageSupport,
  };
}

export interface PlanPriceMeta {
  slug: string;
  displayName: string;
  priceUsd: number;
  billingInterval: 'month' | 'year';
}

/** MRR from active subscriptions at a point in time. */
export function computeMrrUsd(
  subscriptions: readonly Subscription[],
  planByRevisionId: ReadonlyMap<string, PlanPriceMeta>,
  atMs: number
): number {
  let mrr = 0;
  for (const sub of subscriptions) {
    if (!isBillableActive(sub.status)) continue;
    if (sub.createdAt >= atMs) continue;
    const plan = planByRevisionId.get(sub.planRevisionId);
    if (!plan || plan.priceUsd <= 0) continue;
    mrr += plan.billingInterval === 'year' ? plan.priceUsd / 12 : plan.priceUsd;
  }
  return mrr;
}

/** Estimate fee/net when Paddle totals are missing from webhook payload. */
export function estimatePaddleFeeNet(grossUsd: number): { feeUsd: number; netUsd: number } {
  const feeUsd = paymentFeeUsd(grossUsd, PADDLE_FEE);
  return { feeUsd, netUsd: Math.max(0, grossUsd - feeUsd) };
}
