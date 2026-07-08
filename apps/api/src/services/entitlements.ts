import {
  effectiveIncludedCredits,
  effectiveIncludedMinutes,
  resolveSubscriptionRevision,
  selectDefaultRevision,
} from '@lumen/billing-core';
import type {
  EntitlementSnapshot,
  PlanFeatureFlags,
  PlanRevision,
  Subscription,
  UsageAdjustmentTotals,
} from '@lumen/shared-contracts';
import type { ControlPlaneStore } from '../db/port.js';
import { withEffectiveUsage } from './usage-adjustments.js';

const NO_FEATURES: PlanFeatureFlags = {
  aiAssistant: false,
  batchReprocess: false,
  cloudSync: false,
  export: true,
  teamAdmin: false,
};

const TRIAL_PERIOD_MS = 30 * 86_400_000;

function clampNonNeg(n: number): number {
  return n < 0 ? 0 : n;
}

/** Paddle `past_due` / `canceled` must not block an existing trial grant. */
function isBillableSubscriptionStatus(status: Subscription['status']): boolean {
  return status === 'active' || status === 'trialing';
}

/**
 * Compute the authoritative entitlement for a user: pinned plan revision
 * (grandfathered) when subscribed, else the trial grant, else a locked
 * zero-quota snapshot. This is the truth the desktop caches (signed).
 */
export async function buildEntitlement(
  store: ControlPlaneStore,
  userId: string,
  nowMs: number,
  snapshotTtlMs: number
): Promise<EntitlementSnapshot> {
  const subscription = await store.getSubscriptionByUser(userId);
  const rawRollup = await store.getUsageRollup(userId);
  const adjustments = await store.getUsageAdjustmentTotals(
    userId,
    rawRollup.periodStart,
    rawRollup.periodEnd
  );
  const rollup = withEffectiveUsage(rawRollup, adjustments);

  // Per-user admin permission — sourced from the user record, delivered inside
  // the signed entitlement so it cannot be self-granted. This lookup must NEVER
  // be able to fail entitlement building — entitlements gate live sessions, so a
  // store hiccup here (e.g. a not-yet-migrated byok column) would otherwise 500
  // /session/token and kill live transcription. Fail open to managed (false).
  let byokEnabled = false;
  try {
    byokEnabled = (await store.getAppUser(userId))?.byokEnabled ?? false;
  } catch (err) {
    console.warn('[entitlements] byok lookup failed, defaulting to managed:', err);
  }

  let revision: PlanRevision | undefined;
  let status: EntitlementSnapshot['status'] = 'canceled';
  let periodEnd = nowMs;

  const activeSubscription =
    subscription && isBillableSubscriptionStatus(subscription.status) ? subscription : null;

  if (activeSubscription) {
    const byId = new Map((await store.listPlanRevisions()).map((r) => [r.id, r]));
    revision = resolveSubscriptionRevision(activeSubscription, byId);
    status = activeSubscription.status;
    periodEnd = activeSubscription.currentPeriodEnd;
  } else {
    const trial = await store.getTrialGrant(userId);
    if (trial) {
      revision = selectDefaultRevisionForTrial(await store.listPlanRevisions(), nowMs);
      status = 'trialing';
      periodEnd = trial.claimedAt + TRIAL_PERIOD_MS;
      // Trial allowances come from the grant, not the (private) plan revision.
      return finalize({
        userId,
        revision,
        status,
        includedMinutes: trial.minutes,
        aiCredits: trial.aiCredits,
        minutesUsed: rollup.minutesUsed,
        aiCreditsUsed: rollup.aiCreditsUsed,
        periodEnd,
        nowMs,
        snapshotTtlMs,
        adjustments,
        byokEnabled,
      });
    }
  }

  return finalize({
    userId,
    revision,
    status,
    includedMinutes: revision?.includedMinutes ?? 0,
    aiCredits: revision?.aiCredits ?? 0,
    minutesUsed: rollup.minutesUsed,
    aiCreditsUsed: rollup.aiCreditsUsed,
    periodEnd,
    nowMs,
    snapshotTtlMs,
    adjustments,
    byokEnabled,
  });
}

function selectDefaultRevisionForTrial(
  revisions: readonly PlanRevision[],
  _nowMs: number
): PlanRevision | undefined {
  // Trial is a private plan; pick the highest-version trial revision directly.
  return revisions.filter((r) => r.planSlug === 'trial').sort((a, b) => b.version - a.version)[0];
}

function finalize(args: {
  userId: string;
  revision: PlanRevision | undefined;
  status: EntitlementSnapshot['status'];
  includedMinutes: number;
  aiCredits: number;
  minutesUsed: number;
  aiCreditsUsed: number;
  periodEnd: number;
  nowMs: number;
  snapshotTtlMs: number;
  adjustments: UsageAdjustmentTotals;
  /** Admin-granted per-user BYO-key permission (from the user record). Default false. */
  byokEnabled?: boolean;
}): EntitlementSnapshot {
  const includedMinutes = effectiveIncludedMinutes(args.includedMinutes, args.adjustments);
  const aiCredits = effectiveIncludedCredits(args.aiCredits, args.adjustments);
  return {
    userId: args.userId,
    planSlug: args.revision?.planSlug ?? 'none',
    planRevisionId: args.revision?.id ?? 'none',
    status: args.status,
    includedMinutes,
    minutesUsed: args.minutesUsed,
    minutesRemaining: clampNonNeg(includedMinutes - args.minutesUsed),
    aiCredits,
    aiCreditsUsed: args.aiCreditsUsed,
    aiCreditsRemaining: clampNonNeg(aiCredits - args.aiCreditsUsed),
    concurrencyLimit: args.revision?.concurrencyLimit ?? 1,
    features: args.revision?.features ?? NO_FEATURES,
    byokEnabled: args.byokEnabled ?? false,
    periodEnd: args.periodEnd,
    issuedAt: args.nowMs,
    expiresAt: args.nowMs + args.snapshotTtlMs,
  };
}

// re-export for callers that want the default selector (used by config service)
export { selectDefaultRevision };
