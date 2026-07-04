import { randomUUID } from 'node:crypto';
import { estimatePaddleFeeNet } from '@lumen/billing-core';
import type {
  BillingTransaction,
  BillingTransactionKind,
  BillingTransactionStatus,
  PlanRevision,
  Subscription,
} from '@lumen/shared-contracts';
import type { PaddleEvent } from './paddle.js';

function minorUnitsToUsd(value: string | number | undefined): number {
  if (value === undefined) return 0;
  const n = typeof value === 'string' ? Number.parseFloat(value) : value;
  if (!Number.isFinite(n)) return 0;
  return n / 100;
}

function mapTransactionStatus(
  raw: string | undefined,
  eventType: string
): BillingTransactionStatus {
  if (eventType.includes('refund') || raw === 'refunded') return 'refunded';
  if (raw === 'completed' || raw === 'paid' || raw === 'billed') return 'completed';
  if (raw === 'failed' || raw === 'past_due') return 'failed';
  if (raw === 'pending' || raw === 'draft' || raw === 'ready') return 'pending';
  return 'completed';
}

function mapTransactionKind(
  eventType: string,
  status: BillingTransactionStatus
): BillingTransactionKind {
  if (eventType.includes('refund') || status === 'refunded') return 'refund';
  if (eventType.includes('subscription') || eventType.includes('recurring')) {
    return 'subscription_payment';
  }
  return 'subscription_payment';
}

type PaddleTransactionData = PaddleEvent['data'] & {
  subscription_id?: string;
  details?: {
    totals?: Record<string, string | number>;
    line_items?: Array<{ product?: { name?: string }; price?: { description?: string } }>;
  };
  payments?: Array<{ method_details?: { type?: string } }>;
  billed_at?: string;
  created_at?: string;
};

/**
 * Map Paddle transaction.* webhook events into the billing ledger.
 * Returns null when the payload is not a transaction event we persist.
 */
export function mapPaddleTransactionEvent(
  event: PaddleEvent & { data: PaddleTransactionData },
  nowMs: number,
  planByRevisionId?: ReadonlyMap<string, PlanRevision>
): BillingTransaction | null {
  if (!event.event_type.startsWith('transaction.')) return null;
  const data = event.data;
  if (!data.id) return null;

  const userId = data.custom_data?.user_id ?? null;
  const planRevisionId = data.custom_data?.plan_revision_id ?? null;
  const plan = planRevisionId ? planByRevisionId?.get(planRevisionId) : undefined;

  const totals = data.details?.totals ?? {};
  const grossUsd = minorUnitsToUsd(totals.grand_total ?? totals.total);
  const feeUsd = minorUnitsToUsd(totals.fee);
  const discountUsd = minorUnitsToUsd(totals.discount);
  const netFromPaddle = minorUnitsToUsd(totals.balance ?? totals.subtotal);
  const estimated =
    grossUsd > 0 && feeUsd === 0
      ? estimatePaddleFeeNet(grossUsd)
      : { feeUsd, netUsd: netFromPaddle };

  const status = mapTransactionStatus(data.status, event.event_type);
  const kind = mapTransactionKind(event.event_type, status);
  const signedGross = kind === 'refund' ? -Math.abs(grossUsd) : grossUsd;
  const signedNet =
    kind === 'refund'
      ? -Math.abs(netFromPaddle > 0 ? netFromPaddle : grossUsd)
      : netFromPaddle > 0
        ? netFromPaddle
        : estimated.netUsd;

  const occurredRaw = data.billed_at ?? data.created_at;
  const occurredAt = occurredRaw ? Date.parse(occurredRaw) : nowMs;
  const paymentMethod = data.payments?.[0]?.method_details?.type ?? null;
  const lineLabel =
    data.details?.line_items?.[0]?.product?.name ??
    data.details?.line_items?.[0]?.price?.description ??
    null;

  return {
    id: randomUUID(),
    paddleTransactionId: data.id,
    userId,
    paddleCustomerId: data.customer_id ?? null,
    paddleSubscriptionId: data.subscription_id ?? null,
    kind,
    status,
    planRevisionId,
    planSlug: plan?.planSlug ?? null,
    planDisplayName: plan?.displayName ?? lineLabel,
    billingInterval: plan?.billingInterval ?? null,
    grossAmountUsd: signedGross,
    feeAmountUsd: feeUsd,
    netAmountUsd: signedNet,
    discountUsd: discountUsd,
    currency: 'USD',
    paymentGateway: 'paddle',
    paymentMethodType: paymentMethod,
    description: lineLabel ?? (plan ? `${plan.displayName} subscription` : 'Paddle payment'),
    paddleEventId: event.event_id,
    occurredAt: Number.isFinite(occurredAt) ? occurredAt : nowMs,
    createdAt: nowMs,
  };
}

/** Synthetic ledger row after checkout sync when Paddle webhook has not arrived yet. */
export function billingTransactionFromCheckout(args: {
  transactionId: string;
  userId: string;
  subscription: Subscription;
  plan: PlanRevision;
  nowMs: number;
}): BillingTransaction {
  const { feeUsd, netUsd } = estimatePaddleFeeNet(args.plan.priceUsd);
  return {
    id: randomUUID(),
    paddleTransactionId: args.transactionId,
    userId: args.userId,
    paddleCustomerId: args.subscription.paddleCustomerId,
    paddleSubscriptionId: args.subscription.paddleSubscriptionId,
    kind: 'subscription_payment',
    status: 'completed',
    planRevisionId: args.plan.id,
    planSlug: args.plan.planSlug,
    planDisplayName: args.plan.displayName,
    billingInterval: args.plan.billingInterval,
    grossAmountUsd: args.plan.priceUsd,
    feeAmountUsd: feeUsd,
    netAmountUsd: netUsd,
    discountUsd: 0,
    currency: 'USD',
    paymentGateway: 'paddle',
    paymentMethodType: null,
    description: `${args.plan.displayName} — checkout`,
    paddleEventId: null,
    occurredAt: args.nowMs,
    createdAt: args.nowMs,
  };
}

/** Backfill ledger from an existing subscription (dev / migration helper). */
export function billingTransactionFromSubscription(args: {
  subscription: Subscription;
  plan: PlanRevision;
  nowMs: number;
  transactionId?: string;
}): BillingTransaction {
  const { feeUsd, netUsd } = estimatePaddleFeeNet(args.plan.priceUsd);
  const txnId = args.transactionId ?? `seed_${args.subscription.paddleSubscriptionId}`;
  return {
    id: randomUUID(),
    paddleTransactionId: txnId,
    userId: args.subscription.userId,
    paddleCustomerId: args.subscription.paddleCustomerId,
    paddleSubscriptionId: args.subscription.paddleSubscriptionId,
    kind: 'subscription_payment',
    status: 'completed',
    planRevisionId: args.plan.id,
    planSlug: args.plan.planSlug,
    planDisplayName: args.plan.displayName,
    billingInterval: args.plan.billingInterval,
    grossAmountUsd: args.plan.priceUsd,
    feeAmountUsd: feeUsd,
    netAmountUsd: netUsd,
    discountUsd: 0,
    currency: 'USD',
    paymentGateway: 'paddle',
    paymentMethodType: null,
    description: `${args.plan.displayName} — subscription`,
    paddleEventId: null,
    occurredAt: args.subscription.createdAt,
    createdAt: args.nowMs,
  };
}
