import { type PlanPriceMeta, buildRevenueReport } from '@lumen/billing-core';
import type { AdminRevenueReport, PlanRevision } from '@lumen/shared-contracts';
import type { ControlPlaneStore } from '../db/port.js';

export function planPriceMap(revisions: readonly PlanRevision[]): Map<string, PlanPriceMeta> {
  const map = new Map<string, PlanPriceMeta>();
  for (const p of revisions) {
    map.set(p.id, {
      slug: p.planSlug,
      displayName: p.displayName,
      priceUsd: p.priceUsd,
      billingInterval: p.billingInterval,
    });
  }
  return map;
}

export async function buildAdminRevenueReport(
  store: ControlPlaneStore,
  fromMs: number,
  toMs: number
): Promise<AdminRevenueReport> {
  const [transactions, subscriptions, trials, usageAdjustments, plans] = await Promise.all([
    store.listBillingTransactions({ fromMs, toMs, limit: 10_000 }),
    store.listSubscriptions(),
    store.listTrialGrants(),
    store.listUsageAdjustmentsInRange(fromMs, toMs),
    store.listPlanRevisions(),
  ]);

  const planByRevisionId = planPriceMap(plans);
  const computed = buildRevenueReport({
    fromMs,
    toMs,
    transactions,
    subscriptions,
    trials,
    usageAdjustments,
    planByRevisionId,
  });

  return {
    from: fromMs,
    to: toMs,
    summary: {
      grossRevenueUsd: computed.grossRevenueUsd,
      netRevenueUsd: computed.netRevenueUsd,
      feesUsd: computed.feesUsd,
      refundsUsd: computed.refundsUsd,
      transactionCount: computed.transactionCount,
      completedCount: computed.completedCount,
      refundedCount: computed.refundedCount,
      failedCount: computed.failedCount,
      trialGrantsInPeriod: computed.trialGrantsInPeriod,
      activeSubscribersAtEnd: computed.activeSubscribersAtEnd,
      mrrUsd: computed.mrrUsd,
      paymentGateway: 'paddle',
    },
    byPlan: computed.byPlan,
    byMonth: computed.byMonth,
    usageSupport: computed.usageSupport,
  };
}
