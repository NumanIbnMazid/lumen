import { DEFAULT_PLAN_REVISIONS } from '@lumen/billing-core';
import { describe, expect, it } from 'vitest';
import type { PaddleBillingApi } from '../billing/paddle-api.js';
import { InMemoryStore } from '../db/memory.js';
import { buildAccountSummary, createBillingPortalUrl } from './account.js';

class FakePaddle implements PaddleBillingApi {
  paymentMethods = [
    {
      id: 'pm_1',
      type: 'card',
      cardBrand: 'visa',
      last4: '4242',
      expiryMonth: 12,
      expiryYear: 2030,
      savedAt: 1_700_000_000_000,
    },
  ];
  async getTransaction() {
    return null;
  }
  async getSubscriptionDetails() {
    return null;
  }
  async getSubscriptionCustomerId(): Promise<string | null> {
    return 'ctm_test';
  }
  async listPaymentMethods() {
    return this.paymentMethods;
  }
  async createPortalSession() {
    return {
      overviewUrl: 'https://portal.test/overview',
      updatePaymentUrl: 'https://portal.test/update',
      cancelSubscriptionUrl: 'https://portal.test/cancel',
    };
  }
}

const env = {
  snapshotTtlMs: 86_400_000,
  paddlePriceByRevision: {},
  paddleApiKey: 'test_key',
} as const;

describe('buildAccountSummary', () => {
  it('returns entitlement, subscription, payment methods, and plan options', async () => {
    const store = new InMemoryStore(DEFAULT_PLAN_REVISIONS);
    await store.upsertSubscription({
      id: 'sub_1',
      userId: 'pro_user',
      orgId: null,
      paddleSubscriptionId: 'sub_pad',
      paddleCustomerId: 'ctm_test',
      status: 'active',
      planRevisionId: 'rev_pro_1',
      currentPeriodEnd: Date.now() + 86_400_000,
      createdAt: Date.now(),
      canceledAt: null,
    });

    const summary = await buildAccountSummary({
      store,
      userId: 'pro_user',
      nowMs: Date.now(),
      env: env as never,
      paddle: new FakePaddle(),
    });

    expect(summary.entitlement.planSlug).toBe('pro');
    expect(summary.subscription?.plan?.displayName).toBe('Pro');
    expect(summary.paymentMethods).toHaveLength(1);
    expect(summary.planOptions.some((p) => p.isCurrent)).toBe(true);
    expect(summary.billing.portalAvailable).toBe(true);
  });
});

describe('createBillingPortalUrl', () => {
  it('returns update payment portal url', async () => {
    const store = new InMemoryStore(DEFAULT_PLAN_REVISIONS);
    await store.upsertSubscription({
      id: 'sub_1',
      userId: 'pro_user',
      orgId: null,
      paddleSubscriptionId: 'sub_pad',
      paddleCustomerId: 'ctm_test',
      status: 'active',
      planRevisionId: 'rev_pro_1',
      currentPeriodEnd: Date.now() + 86_400_000,
      createdAt: Date.now(),
      canceledAt: null,
    });

    const url = await createBillingPortalUrl({
      store,
      userId: 'pro_user',
      intent: 'update_payment',
      paddle: new FakePaddle(),
    });
    expect(url).toBe('https://portal.test/update');
  });
});
