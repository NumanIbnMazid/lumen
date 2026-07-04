import { z } from 'zod';
import { Count, EpochMs, UsdAmount } from './primitives.js';

export const AdminRevenueReportQuery = z.object({
  from: EpochMs,
  to: EpochMs,
});
export type AdminRevenueReportQuery = z.infer<typeof AdminRevenueReportQuery>;

export const RevenuePlanBreakdownRow = z.object({
  planSlug: z.string(),
  planDisplayName: z.string(),
  transactionCount: Count,
  grossRevenueUsd: UsdAmount,
  netRevenueUsd: UsdAmount,
  feesUsd: UsdAmount,
  refundsUsd: UsdAmount,
});
export type RevenuePlanBreakdownRow = z.infer<typeof RevenuePlanBreakdownRow>;

export const RevenueMonthBreakdownRow = z.object({
  /** YYYY-MM */
  month: z.string().min(1),
  grossRevenueUsd: UsdAmount,
  netRevenueUsd: UsdAmount,
  feesUsd: UsdAmount,
  refundsUsd: UsdAmount,
  transactionCount: Count,
});
export type RevenueMonthBreakdownRow = z.infer<typeof RevenueMonthBreakdownRow>;

export const RevenueUsageSupportSummary = z.object({
  adjustmentCount: Count,
  bonusMinutesGranted: Count,
  bonusAiCreditsGranted: Count,
  usageMinutesReduced: Count,
  usageAiCreditsReduced: Count,
});
export type RevenueUsageSupportSummary = z.infer<typeof RevenueUsageSupportSummary>;

export const AdminRevenueReport = z.object({
  from: EpochMs,
  to: EpochMs,
  summary: z.object({
    grossRevenueUsd: UsdAmount,
    netRevenueUsd: UsdAmount,
    feesUsd: UsdAmount,
    refundsUsd: UsdAmount,
    transactionCount: Count,
    completedCount: Count,
    refundedCount: Count,
    failedCount: Count,
    trialGrantsInPeriod: Count,
    activeSubscribersAtEnd: Count,
    mrrUsd: UsdAmount,
    paymentGateway: z.string(),
  }),
  byPlan: z.array(RevenuePlanBreakdownRow),
  byMonth: z.array(RevenueMonthBreakdownRow),
  usageSupport: RevenueUsageSupportSummary,
});
export type AdminRevenueReport = z.infer<typeof AdminRevenueReport>;
