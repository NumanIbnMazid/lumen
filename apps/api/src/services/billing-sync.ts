import type { Subscription } from '@lumen/shared-contracts';
import type { PaddleBillingApi } from '../billing/paddle-api.js';
import { mapPaddleSubscriptionRecord } from '../billing/paddle.js';
import { billingTransactionFromCheckout } from '../billing/transaction-map.js';
import type { ControlPlaneStore } from '../db/port.js';
import type { ApiEnv } from '../env.js';

export type SyncCheckoutResult =
  | { ok: true; subscription: Subscription }
  | { ok: false; reason: string };

/**
 * Pull subscription state from Paddle after checkout.completed. Webhooks are
 * authoritative in production, but localhost cannot receive them without a
 * tunnel — this gives immediate plan activation in dev.
 */
export async function syncCheckoutTransaction(args: {
  store: ControlPlaneStore;
  userId: string;
  transactionId: string;
  nowMs: number;
  env: ApiEnv;
  paddle: PaddleBillingApi;
}): Promise<SyncCheckoutResult> {
  if (!args.env.paddleApiKey) {
    return { ok: false, reason: 'paddle_api_not_configured' };
  }

  const transaction = await args.paddle.getTransaction(args.transactionId);
  if (!transaction) return { ok: false, reason: 'transaction_not_found' };

  let userId = transaction.customData.user_id;
  let planRevisionId = transaction.customData.plan_revision_id;
  let subscriptionId = transaction.subscriptionId;
  let customerId = transaction.customerId;
  let status = transaction.status ?? 'active';
  let periodEndMs = args.nowMs + 30 * 86_400_000;

  if (subscriptionId) {
    const subscription = await args.paddle.getSubscriptionDetails(subscriptionId);
    if (subscription) {
      userId = userId || subscription.customData.user_id;
      planRevisionId = planRevisionId || subscription.customData.plan_revision_id;
      customerId = customerId || subscription.customerId;
      status = subscription.status;
      periodEndMs = subscription.periodEndMs;
    }
  } else {
    // Paddle may attach subscription_id a moment after checkout.completed.
    await sleep(1500);
    const retry = await args.paddle.getTransaction(args.transactionId);
    if (retry?.subscriptionId) {
      subscriptionId = retry.subscriptionId;
      customerId = customerId || retry.customerId;
      userId = userId || retry.customData.user_id;
      planRevisionId = planRevisionId || retry.customData.plan_revision_id;
      const subscription = await args.paddle.getSubscriptionDetails(subscriptionId);
      if (subscription) {
        userId = userId || subscription.customData.user_id;
        planRevisionId = planRevisionId || subscription.customData.plan_revision_id;
        customerId = customerId || subscription.customerId;
        status = subscription.status;
        periodEndMs = subscription.periodEndMs;
      }
    }
  }

  if (!userId || userId !== args.userId) {
    return { ok: false, reason: 'forbidden' };
  }
  if (!planRevisionId) {
    return { ok: false, reason: 'missing_plan_revision' };
  }
  if (!subscriptionId) {
    return { ok: false, reason: 'subscription_pending' };
  }

  const row = mapPaddleSubscriptionRecord({
    paddleSubscriptionId: subscriptionId,
    paddleCustomerId: customerId,
    status,
    userId,
    planRevisionId,
    periodEndMs,
    nowMs: args.nowMs,
  });
  const existing = await args.store.getSubscriptionByUser(userId);
  if (existing) {
    row.createdAt = existing.createdAt;
    if (row.status !== 'canceled') row.canceledAt = null;
  }
  await args.store.upsertSubscription(row);
  const plan = await args.store.getPlanRevision(planRevisionId);
  if (plan) {
    await args.store.upsertBillingTransaction(
      billingTransactionFromCheckout({
        transactionId: args.transactionId,
        userId,
        subscription: row,
        plan,
        nowMs: args.nowMs,
      })
    );
  }
  return { ok: true, subscription: row };
}

export function isBillableEntitlement(planSlug: string, status: string): boolean {
  return planSlug !== 'none' && (status === 'active' || status === 'trialing');
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}
