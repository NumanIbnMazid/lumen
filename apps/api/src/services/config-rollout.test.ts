import { describe, expect, it } from 'vitest';
import { InMemoryStore } from '../db/memory.js';
import {
  advanceConfigRollout,
  cancelConfigRollout,
  cohortForFraction,
  createConfigRollout,
} from './config-rollout.js';

describe('cohortForFraction', () => {
  it('returns deterministic ordered slice', () => {
    expect(cohortForFraction(['u_c', 'u_a', 'u_b'], 0.1)).toEqual(['u_a']);
    expect(cohortForFraction(['u_c', 'u_a', 'u_b'], 0.34)).toEqual(['u_a', 'u_b']);
    expect(cohortForFraction(['u_c', 'u_a', 'u_b'], 1)).toEqual(['u_a', 'u_b', 'u_c']);
  });
});

describe('config rollout lifecycle', () => {
  it.each([false, true])(
    'applies inherited speaker mode without storing null (replace=%s)',
    async (replace) => {
      const store = new InMemoryStore();
      await store.seedOverride('u_a', { speakerIdentitySource: 'vendor', maxSpeakers: 7 });
      const now = 1_700_000_000_000;
      const job = await createConfigRollout(
        store,
        {
          target: { userIds: ['u_a'] },
          override: { speakerIdentitySource: null, chatModel: 'gpt-5-nano' },
          replace,
          canaryFraction: 1,
        },
        'admin',
        now
      );
      await advanceConfigRollout(store, job.id, {}, now + 1);
      expect(await store.getUserConfigOverride('u_a')).toEqual(
        replace ? { chatModel: 'gpt-5-nano' } : { maxSpeakers: 7, chatModel: 'gpt-5-nano' }
      );
    }
  );
  async function seedCohort(store: InMemoryStore) {
    for (const userId of ['u_a', 'u_b', 'u_c']) {
      await store.seedSubscription({
        id: `sub_${userId}`,
        userId,
        orgId: null,
        paddleSubscriptionId: `pad_${userId}`,
        paddleCustomerId: null,
        status: 'active',
        planRevisionId: 'rev_pro_1',
        currentPeriodEnd: Date.now() + 86_400_000,
        createdAt: Date.now(),
        canceledAt: null,
      });
    }
  }

  it('applies canary fraction on advance', async () => {
    const store = new InMemoryStore();
    await seedCohort(store);
    const now = 1_700_000_000_000;
    const job = await createConfigRollout(
      store,
      {
        target: { planRevisionId: 'rev_pro_1' },
        override: { chatModel: 'gpt-5-nano' },
        canaryFraction: 0.1,
      },
      'admin_1',
      now
    );
    expect(job.cohortUserIds).toHaveLength(3);

    const advanced = await advanceConfigRollout(store, job.id, {}, now + 1);
    expect(advanced.appliedUserIds).toEqual(['u_a']);
    const override = await store.getUserConfigOverride('u_a');
    expect(override?.chatModel).toBe('gpt-5-nano');
  });

  it('promotes remaining cohort', async () => {
    const store = new InMemoryStore();
    await seedCohort(store);
    const now = 1_700_000_000_000;
    const job = await createConfigRollout(
      store,
      {
        target: { planRevisionId: 'rev_pro_1' },
        override: { liveAccuracy: 'standard' },
        canaryFraction: 0.1,
      },
      null,
      now
    );
    const done = await advanceConfigRollout(store, job.id, { promoteAll: true }, now + 1);
    expect(done.status).toBe('complete');
    expect(done.appliedUserIds.sort()).toEqual(['u_a', 'u_b', 'u_c']);
  });

  it('cancels open rollout', async () => {
    const store = new InMemoryStore();
    await seedCohort(store);
    const job = await createConfigRollout(
      store,
      {
        target: { planRevisionId: 'rev_pro_1' },
        override: { chatModel: 'gpt-5-nano' },
      },
      null,
      Date.now()
    );
    const cancelled = await cancelConfigRollout(store, job.id, Date.now());
    expect(cancelled.status).toBe('cancelled');
  });
});
