import type { PlanRevision, Subscription } from '@lumen/shared-contracts';

/**
 * Plan-revision resolution. The core invariant: an active subscription is
 * served by the revision it is pinned to (`planRevisionId`), regardless of any
 * newer revision. New revisions only affect NEW subscribers, which is how we
 * protect existing users from vendor-cost-driven price changes.
 */

/** Pick the revision a NEW subscriber to `planSlug` should get at `nowMs`. */
export function selectDefaultRevision(
  revisions: readonly PlanRevision[],
  planSlug: string,
  nowMs: number
): PlanRevision | undefined {
  const candidates = revisions
    .filter((r) => r.planSlug === planSlug && r.isPublic && r.effectiveFrom <= nowMs)
    .sort((a, b) => b.version - a.version);
  return candidates[0];
}

/** Resolve the (grandfathered) revision an existing subscription is served by. */
export function resolveSubscriptionRevision(
  subscription: Subscription,
  revisionsById: ReadonlyMap<string, PlanRevision>
): PlanRevision | undefined {
  return revisionsById.get(subscription.planRevisionId);
}

export interface MigrationAdvice {
  /** Whether a newer public revision exists for the subscription's plan. */
  newerRevisionAvailable: boolean;
  currentRevisionId: string;
  targetRevisionId: string | null;
  /** Migrating mid-period is never silent; this is the earliest safe moment. */
  applyAt: 'next_renewal';
}

/**
 * Whether an existing subscription should be offered a migration at renewal,
 * and to which revision. Pure advice — it never mutates the subscription.
 */
export function migrationAdvice(
  subscription: Subscription,
  revisions: readonly PlanRevision[],
  revisionsById: ReadonlyMap<string, PlanRevision>,
  nowMs: number
): MigrationAdvice {
  const current = resolveSubscriptionRevision(subscription, revisionsById);
  const slug = current?.planSlug;
  const target = slug ? selectDefaultRevision(revisions, slug, nowMs) : undefined;
  const newer =
    !!target && !!current && target.version > current.version && target.id !== current.id;
  return {
    newerRevisionAvailable: newer,
    currentRevisionId: subscription.planRevisionId,
    targetRevisionId: newer && target ? target.id : null,
    applyAt: 'next_renewal',
  };
}
