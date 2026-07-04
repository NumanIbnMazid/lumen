import { secondsToMinutes, usdToCredits } from '@lumen/billing-core';
import type {
  PlanRevision,
  Subscription,
  TrialGrant,
  UsageEvent,
  UsageRollup,
} from '@lumen/shared-contracts';

const MONTH_MS = 30 * 86_400_000;
const YEAR_MS = 365 * 86_400_000;

export interface UsagePeriod {
  periodStart: number;
  periodEnd: number;
}

function isBillableSubscription(status: Subscription['status']): boolean {
  return status === 'active' || status === 'trialing';
}

/** Billing window for quota rollups (subscription period or trial grant). */
export function resolveUsagePeriod(args: {
  subscription: Subscription | null;
  trial: TrialGrant | null;
  planRevision: PlanRevision | null;
}): UsagePeriod {
  const { subscription, trial, planRevision } = args;
  if (subscription && isBillableSubscription(subscription.status)) {
    const periodEnd = subscription.currentPeriodEnd;
    const intervalMs = planRevision?.billingInterval === 'year' ? YEAR_MS : MONTH_MS;
    const windowStart = periodEnd - intervalMs;
    // First partial billing period: count usage from subscription start, not before.
    const periodStart = Math.max(windowStart, subscription.createdAt);
    return { periodStart, periodEnd };
  }
  if (trial) {
    return { periodStart: trial.claimedAt, periodEnd: trial.claimedAt + MONTH_MS };
  }
  return { periodStart: 0, periodEnd: Number.MAX_SAFE_INTEGER };
}

export function usageDeltasFromEvent(e: UsageEvent): { minutes: number; aiCredits: number } {
  if (e.kind === 'stt.stream.tick' || e.kind === 'stt.batch.complete') {
    return { minutes: secondsToMinutes(e.billableSeconds ?? 0), aiCredits: 0 };
  }
  const fromCost = usdToCredits(e.estCostUsd);
  if (fromCost > 0) {
    return { minutes: 0, aiCredits: fromCost };
  }
  const tokens = (e.inTokens ?? 0) + (e.outTokens ?? 0);
  if (tokens > 0) {
    return { minutes: 0, aiCredits: 1 };
  }
  // Completed LLM proxy calls always land as chat.complete / recap.complete rows.
  return { minutes: 0, aiCredits: 1 };
}

export function emptyRollup(userId: string, period: UsagePeriod): UsageRollup {
  return {
    userId,
    periodStart: period.periodStart,
    periodEnd: period.periodEnd,
    minutesUsed: 0,
    aiCreditsUsed: 0,
  };
}
