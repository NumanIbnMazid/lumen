import { describe, expect, it } from 'vitest';
import { InMemoryStore } from '../db/memory.js';
import {
  applyBulkUserConfigOverride,
  mergeUserConfigOverridePatch,
  resolveBulkOverrideTargets,
} from './admin-user-config.js';

describe('resolveBulkOverrideTargets', () => {
  it('collects subscribers for a plan revision', async () => {
    const store = new InMemoryStore();
    await store.seedSubscription({
      id: 'sub_1',
      userId: 'u_a',
      orgId: null,
      paddleSubscriptionId: 'pad_1',
      paddleCustomerId: null,
      status: 'active',
      planRevisionId: 'rev_pro_1',
      currentPeriodEnd: Date.now() + 86_400_000,
      createdAt: Date.now(),
      canceledAt: null,
    });
    await store.seedSubscription({
      id: 'sub_2',
      userId: 'u_b',
      orgId: null,
      paddleSubscriptionId: 'pad_2',
      paddleCustomerId: null,
      status: 'active',
      planRevisionId: 'rev_starter_1',
      currentPeriodEnd: Date.now() + 86_400_000,
      createdAt: Date.now(),
      canceledAt: null,
    });

    const ids = await resolveBulkOverrideTargets(store, {
      planRevisionId: 'rev_pro_1',
    });
    expect(ids).toEqual(['u_a']);
  });

  it('merges explicit user ids with plan cohort', async () => {
    const store = new InMemoryStore();
    await store.seedSubscription({
      id: 'sub_1',
      userId: 'u_pro',
      orgId: null,
      paddleSubscriptionId: 'pad_1',
      paddleCustomerId: null,
      status: 'active',
      planRevisionId: 'rev_pro_1',
      currentPeriodEnd: Date.now() + 86_400_000,
      createdAt: Date.now(),
      canceledAt: null,
    });

    const ids = await resolveBulkOverrideTargets(store, {
      userIds: ['u_extra'],
      planRevisionId: 'rev_pro_1',
    });
    expect(ids.sort()).toEqual(['u_extra', 'u_pro'].sort());
  });
});

describe('applyBulkUserConfigOverride', () => {
  it.each([false, true])('clears source without persisting null (replace=%s)', async (replace) => {
    const store = new InMemoryStore();
    await store.seedOverride('u1', { speakerIdentitySource: 'vendor', maxSpeakers: 7 });
    await applyBulkUserConfigOverride(store, {
      userIds: ['u1'],
      replace,
      override: { speakerIdentitySource: null, chatModel: 'gpt-5-nano' },
    });
    expect(await store.getUserConfigOverride('u1')).toEqual(
      replace ? { chatModel: 'gpt-5-nano' } : { maxSpeakers: 7, chatModel: 'gpt-5-nano' }
    );
  });
  it('merges override fields by default', async () => {
    const store = new InMemoryStore();
    await store.seedOverride('u1', { liveAccuracy: 'enhanced' });

    await applyBulkUserConfigOverride(store, {
      userIds: ['u1'],
      override: { chatModel: 'gpt-5-nano' },
    });

    const override = await store.getUserConfigOverride('u1');
    expect(override).toMatchObject({ liveAccuracy: 'enhanced', chatModel: 'gpt-5-nano' });
  });

  it('replaces override when replace=true', async () => {
    const store = new InMemoryStore();
    await store.seedOverride('u1', { liveAccuracy: 'enhanced', chatModel: 'old' });

    await applyBulkUserConfigOverride(store, {
      userIds: ['u1'],
      replace: true,
      override: { chatModel: 'gpt-5-nano' },
    });

    const override = await store.getUserConfigOverride('u1');
    expect(override).toEqual({ chatModel: 'gpt-5-nano' });
  });
});

describe('mergeUserConfigOverridePatch', () => {
  it('distinguishes omission from explicit inheritance', () => {
    const existing = { speakerIdentitySource: 'vendor' as const, maxSpeakers: 7 };
    expect(mergeUserConfigOverridePatch(existing, {})).toEqual(existing);
    expect(mergeUserConfigOverridePatch(existing, { speakerIdentitySource: null })).toEqual({
      maxSpeakers: 7,
    });
    expect(existing.speakerIdentitySource).toBe('vendor');
  });
  it('layers patch onto existing override', () => {
    expect(
      mergeUserConfigOverridePatch({ liveAccuracy: 'standard' }, { chatModel: 'gpt-5-nano' })
    ).toEqual({
      liveAccuracy: 'standard',
      chatModel: 'gpt-5-nano',
    });
  });
});
