import { defaultRoutingPolicy } from '@lumen/ai-providers';
import type { ControlPlaneStore } from '../db/port.js';

/** Store surface this seeder needs — a subset of {@link ControlPlaneStore}. */
type RoutingPolicyStore = Pick<ControlPlaneStore, 'getRoutingPolicy' | 'setRoutingPolicy'>;

/**
 * Persist the default vendor routing policy on boot when the store has none yet
 * (LUM-0043). Idempotent: it only writes when no policy is stored, so restarts
 * and existing operator-edited policies are never clobbered.
 *
 * Making the default concrete on first boot means the admin editor and the
 * routing-policy preview always have a real, versioned policy to load and diff
 * against — instead of the in-memory fallback that leaves a fresh DB with nothing
 * to show.
 */
export async function ensureDefaultRoutingPolicy(
  store: RoutingPolicyStore,
  at: number
): Promise<boolean> {
  const existing = await store.getRoutingPolicy();
  if (existing) return false;
  await store.setRoutingPolicy(defaultRoutingPolicy(at));
  return true;
}
