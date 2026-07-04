import { mergeEffectiveConfig, resolveSubscriptionRevision } from '@lumen/billing-core';
import type { EffectiveManagedConfig, PlanRevision } from '@lumen/shared-contracts';
import type { ControlPlaneStore } from '../db/port.js';

/**
 * Resolve the effective managed config a desktop client receives via
 * `/me/config`: global app_config <- plan revision technical profile <-
 * per-user override (locks honoured). Never contains vendor secrets.
 */
export async function buildEffectiveConfig(
  store: ControlPlaneStore,
  userId: string
): Promise<EffectiveManagedConfig> {
  const revisions = await store.listPlanRevisions();
  const revision = await resolveActiveRevision(store, userId, revisions);
  const global = await store.getGlobalConfigDefaults();
  const userOverride = (await store.getUserConfigOverride(userId)) ?? undefined;

  return mergeEffectiveConfig({
    plan: revision.technical,
    global,
    ...(userOverride ? { userOverride } : {}),
  });
}

async function resolveActiveRevision(
  store: ControlPlaneStore,
  userId: string,
  revisions: readonly PlanRevision[]
): Promise<PlanRevision> {
  const subscription = await store.getSubscriptionByUser(userId);
  if (subscription) {
    const byId = new Map(revisions.map((r) => [r.id, r]));
    const resolved = resolveSubscriptionRevision(subscription, byId);
    if (resolved) return resolved;
  }
  // Fall back to the trial baseline so even un-subscribed clients get a sane,
  // fully-locked technical profile.
  const trial = revisions
    .filter((r) => r.planSlug === 'trial')
    .sort((a, b) => b.version - a.version)[0];
  const fallback = trial ?? revisions[0];
  if (!fallback) throw new Error('no plan revisions configured');
  return fallback;
}
