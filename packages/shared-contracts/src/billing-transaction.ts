import { z } from 'zod';
import { BillingInterval } from './primitives.js';
import { Count, EpochMs, UsdAmount } from './primitives.js';

export const BILLING_TRANSACTION_STATUSES = ['completed', 'refunded', 'failed', 'pending'] as const;
export const BillingTransactionStatus = z.enum(BILLING_TRANSACTION_STATUSES);
export type BillingTransactionStatus = z.infer<typeof BillingTransactionStatus>;

export const BILLING_TRANSACTION_KINDS = ['subscription_payment', 'one_time', 'refund'] as const;
export const BillingTransactionKind = z.enum(BILLING_TRANSACTION_KINDS);
export type BillingTransactionKind = z.infer<typeof BillingTransactionKind>;

/** Immutable payment ledger row (Paddle MoR or future gateways). */
export const BillingTransaction = z.object({
  id: z.string().min(1),
  paddleTransactionId: z.string().min(1).nullable(),
  userId: z.string().min(1).nullable(),
  paddleCustomerId: z.string().min(1).nullable(),
  paddleSubscriptionId: z.string().min(1).nullable(),
  kind: BillingTransactionKind,
  status: BillingTransactionStatus,
  planRevisionId: z.string().min(1).nullable(),
  planSlug: z.string().min(1).nullable(),
  planDisplayName: z.string().min(1).nullable(),
  billingInterval: BillingInterval.nullable(),
  grossAmountUsd: UsdAmount,
  feeAmountUsd: UsdAmount,
  netAmountUsd: UsdAmount,
  discountUsd: UsdAmount,
  currency: z.string().min(1),
  paymentGateway: z.string().min(1),
  paymentMethodType: z.string().min(1).nullable(),
  description: z.string().min(1).nullable(),
  paddleEventId: z.string().min(1).nullable(),
  occurredAt: EpochMs,
  createdAt: EpochMs,
});
export type BillingTransaction = z.infer<typeof BillingTransaction>;

export const AdminTransactionsQuery = z.object({
  from: EpochMs.optional(),
  to: EpochMs.optional(),
  userId: z.string().min(1).optional(),
  status: BillingTransactionStatus.optional(),
  limit: z.number().int().min(1).max(500).optional(),
});
export type AdminTransactionsQuery = z.infer<typeof AdminTransactionsQuery>;

export const AdminTransactionsResponse = z.object({
  transactions: z.array(BillingTransaction),
  total: Count,
});
export type AdminTransactionsResponse = z.infer<typeof AdminTransactionsResponse>;
