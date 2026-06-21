import { resolveSubscriptionRevision } from '@lumen/billing-core';
import type {
  AccountPlanOption,
  AccountSummaryResponse,
  PortalSessionRequest,
  Subscription,
} from '@lumen/shared-contracts';
import type { PaddleBillingApi } from '../billing/paddle-api.js';
import type { ControlPlaneStore } from '../db/port.js';
import type { ApiEnv } from '../env.js';
import { buildEntitlement } from './entitlements.js';

function resolvePaddlePriceId(
  revision: { id: string; paddlePriceId?: string | null },
  env: ApiEnv
): string | null {
  return revision.paddlePriceId ?? env.paddlePriceByRevision[revision.id] ?? null;
}

async function ensurePaddleCustomerId(
  store: ControlPlaneStore,
  subscription: Subscription,
  paddle: PaddleBillingApi
): Promise<Subscription> {
  if (subscription.paddleCustomerId || !subscription.paddleSubscriptionId) return subscription;
  const customerId = await paddle.getSubscriptionCustomerId(subscription.paddleSubscriptionId);
  if (!customerId) return subscription;
  const updated = { ...subscription, paddleCustomerId: customerId };
  await store.upsertSubscription(updated);
  return updated;
}

export async function buildAccountSummary(args: {
  store: ControlPlaneStore;
  userId: string;
  nowMs: number;
  env: ApiEnv;
  paddle: PaddleBillingApi;
}): Promise<AccountSummaryResponse> {
  const { store, userId, nowMs, env, paddle } = args;
  const entitlement = await buildEntitlement(store, userId, nowMs, env.snapshotTtlMs);

  let subscription = await store.getSubscriptionByUser(userId);
  if (subscription) {
    subscription = await ensurePaddleCustomerId(store, subscription, paddle);
  }

  const trial = await store.getTrialGrant(userId);
  const revisions = await store.listPlanRevisions();
  const byId = new Map(revisions.map((r) => [r.id, r]));

  const subscriptionView = subscription
    ? {
        subscription,
        plan: resolveSubscriptionRevision(subscription, byId) ?? null,
      }
    : null;

  const publicPlans = revisions.filter((p) => p.isPublic && p.planSlug !== 'trial');
  const latestBySlug = new Map<string, (typeof publicPlans)[number]>();
  for (const plan of publicPlans) {
    const current = latestBySlug.get(plan.planSlug);
    if (!current || plan.version > current.version) latestBySlug.set(plan.planSlug, plan);
  }

  const planOptions: AccountPlanOption[] = [...latestBySlug.values()]
    .sort((a, b) => a.priceUsd - b.priceUsd)
    .map((plan) => ({
      plan,
      isCurrent: plan.id === entitlement.planRevisionId,
      paddlePriceId: resolvePaddlePriceId(plan, env),
    }));

  let paymentMethods: AccountSummaryResponse['paymentMethods'] = [];
  let portalAvailable = false;
  let billingMessage: string | null = null;
  const customerId = subscription?.paddleCustomerId ?? null;

  if (customerId && env.paddleApiKey) {
    try {
      paymentMethods = await paddle.listPaymentMethods(customerId);
      portalAvailable = true;
    } catch {
      billingMessage = 'Could not load saved payment methods from Paddle.';
      portalAvailable = true;
    }
  } else if (subscription?.paddleSubscriptionId && !env.paddleApiKey) {
    billingMessage =
      'Add LUMEN_PADDLE_API_KEY to the API server to show saved cards and open the billing portal.';
  } else if (!subscription) {
    billingMessage = 'Subscribe or claim a free trial to manage billing here.';
  } else {
    billingMessage = 'Billing details will appear after your first Paddle checkout completes.';
  }

  return {
    entitlement,
    subscription: subscriptionView,
    trial,
    paymentMethods,
    planOptions,
    billing: {
      portalAvailable,
      paddleCustomerId: customerId,
      message: billingMessage,
    },
  };
}

export async function createBillingPortalUrl(args: {
  store: ControlPlaneStore;
  userId: string;
  intent: PortalSessionRequest['intent'];
  paddle: PaddleBillingApi;
}): Promise<string> {
  let subscription = await args.store.getSubscriptionByUser(args.userId);
  if (!subscription) throw new Error('no_subscription');
  subscription = await ensurePaddleCustomerId(args.store, subscription, args.paddle);
  const customerId = subscription.paddleCustomerId;
  if (!customerId) throw new Error('no_paddle_customer');

  const subIds = subscription.paddleSubscriptionId ? [subscription.paddleSubscriptionId] : [];
  const session = await args.paddle.createPortalSession(customerId, subIds);

  switch (args.intent) {
    case 'update_payment':
      if (session.updatePaymentUrl) return session.updatePaymentUrl;
      return session.overviewUrl;
    case 'cancel':
      if (session.cancelSubscriptionUrl) return session.cancelSubscriptionUrl;
      return session.overviewUrl;
    default:
      return session.overviewUrl;
  }
}
