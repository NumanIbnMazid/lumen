import { z } from 'zod';
import { EntitlementSnapshot } from './entitlements.js';
import { PlanRevision } from './plans.js';
import { EpochMs } from './primitives.js';
import { Subscription, TrialGrant } from './subscription.js';

/** Saved card summary from Paddle (no PAN — last4 + brand only). */
export const AccountPaymentMethod = z.object({
  id: z.string().min(1),
  type: z.string().min(1),
  cardBrand: z.string().nullable(),
  last4: z.string().nullable(),
  expiryMonth: z.number().int().nullable(),
  expiryYear: z.number().int().nullable(),
  savedAt: EpochMs.nullable(),
});
export type AccountPaymentMethod = z.infer<typeof AccountPaymentMethod>;

export const AccountPlanOption = z.object({
  plan: PlanRevision,
  isCurrent: z.boolean(),
  paddlePriceId: z.string().nullable(),
});
export type AccountPlanOption = z.infer<typeof AccountPlanOption>;

export const AccountSubscriptionView = z.object({
  subscription: Subscription,
  plan: PlanRevision.nullable(),
});
export type AccountSubscriptionView = z.infer<typeof AccountSubscriptionView>;

export const AccountSummaryResponse = z.object({
  entitlement: EntitlementSnapshot,
  subscription: AccountSubscriptionView.nullable(),
  trial: TrialGrant.nullable(),
  paymentMethods: z.array(AccountPaymentMethod),
  planOptions: z.array(AccountPlanOption),
  billing: z.object({
    portalAvailable: z.boolean(),
    paddleCustomerId: z.string().nullable(),
    message: z.string().nullable(),
  }),
});
export type AccountSummaryResponse = z.infer<typeof AccountSummaryResponse>;

export const PortalSessionRequest = z.object({
  intent: z.enum(['overview', 'update_payment', 'cancel']).default('overview'),
});
export type PortalSessionRequest = z.infer<typeof PortalSessionRequest>;

export const PortalSessionResponse = z.object({
  url: z.string().url(),
  intent: PortalSessionRequest.shape.intent,
});
export type PortalSessionResponse = z.infer<typeof PortalSessionResponse>;

export const SyncCheckoutRequest = z.object({
  transactionId: z.string().min(1),
});
export type SyncCheckoutRequest = z.infer<typeof SyncCheckoutRequest>;

export const BillingStatusResponse = z.object({
  active: z.boolean(),
  planSlug: z.string(),
  status: z.string(),
  hasSubscription: z.boolean(),
});
export type BillingStatusResponse = z.infer<typeof BillingStatusResponse>;
