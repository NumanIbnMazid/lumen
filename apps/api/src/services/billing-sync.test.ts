import { DEFAULT_PLAN_REVISIONS } from '@lumen/billing-core';
import { describe, expect, it } from 'vitest';
import type { PaddleBillingApi } from '../billing/paddle-api.js';
import { InMemoryStore } from '../db/memory.js';
import { syncCheckoutTransaction } from './billing-sync.js';

class FakePaddle implements PaddleBillingApi {
  async getTransaction() {
    return {
      id: 'txn_1',
      subscriptionId: 'sub_pad_1',
      customerId: 'ctm_1',
      customData: { user_id: 'pro_user', plan_revision_id: 'rev_pro_1' },
      status: 'completed',
    };
  }
  async getSubscriptionDetails() {
    return {
      id: 'sub_pad_1',
      customerId: 'ctm_1',
      status: 'active',
      customData: { user_id: 'pro_user', plan_revision_id: 'rev_pro_1' },
      periodEndMs: 1_800_000_000_000,
    };
  }
  async getSubscriptionCustomerId() {
    return 'ctm_1';
  }
  async listPaymentMethods() {
    return [];
  }
  async createPortalSession() {
    return { overviewUrl: 'https://x', updatePaymentUrl: null, cancelSubscriptionUrl: null };
  }
}

describe('syncCheckoutTransaction', () => {
  it('upserts subscription from Paddle transaction', async () => {
    const store = new InMemoryStore(DEFAULT_PLAN_REVISIONS);
    const result = await syncCheckoutTransaction({
      store,
      userId: 'pro_user',
      transactionId: 'txn_1',
      nowMs: 1_700_000_000_000,
      env: { paddleApiKey: 'key' } as never,
      paddle: new FakePaddle(),
    });
    expect(result.ok).toBe(true);
    const sub = await store.getSubscriptionByUser('pro_user');
    expect(sub?.paddleSubscriptionId).toBe('sub_pad_1');
    expect(sub?.planRevisionId).toBe('rev_pro_1');
  });
});
