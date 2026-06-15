import { DEFAULT_PLAN_REVISIONS } from '@lumen/billing-core';
import type { TrialClaimRequest } from '@lumen/shared-contracts';
import type { ControlPlaneStore } from '../db/port.js';

export type TrialClaimResult =
  | { ok: true; minutes: number; aiCredits: number }
  | { ok: false; reason: 'already_claimed' | 'device_used' | 'has_subscription' };

export async function claimTrial(
  store: ControlPlaneStore,
  userId: string,
  body: TrialClaimRequest,
  nowMs: number
): Promise<TrialClaimResult> {
  const existingSub = await store.getSubscriptionByUser(userId);
  if (existingSub && existingSub.status !== 'canceled') {
    return { ok: false, reason: 'has_subscription' };
  }
  const existingTrial = await store.getTrialGrant(userId);
  if (existingTrial) return { ok: false, reason: 'already_claimed' };

  const deviceUsed = await store.getTrialByDeviceFingerprint(body.deviceFingerprint);
  if (deviceUsed) return { ok: false, reason: 'device_used' };

  const trialPlan = DEFAULT_PLAN_REVISIONS.find((p) => p.planSlug === 'trial');
  const minutes = trialPlan?.includedMinutes ?? 60;
  const aiCredits = trialPlan?.aiCredits ?? 200;

  await store.upsertTrialGrant({
    id: `trial_${userId}`,
    userId,
    minutes,
    aiCredits,
    deviceFingerprint: body.deviceFingerprint,
    claimedAt: nowMs,
  });

  return { ok: true, minutes, aiCredits };
}
