import type { UserConfigOverride } from '@lumen/billing-core';
import type {
  AdvanceConfigRolloutRequest,
  ConfigRolloutJob,
  ConfigRolloutTarget,
  CreateConfigRolloutRequest,
  UserConfigOverrideRequest,
} from '@lumen/shared-contracts';
import type { ControlPlaneStore } from '../db/port.js';
import { resolveBulkOverrideTargets } from './admin-user-config.js';

function stableSort(ids: readonly string[]): string[] {
  return [...ids].sort((a, b) => a.localeCompare(b));
}

export function cohortForFraction(cohort: readonly string[], fraction: number): string[] {
  const ordered = stableSort(cohort);
  if (fraction <= 0 || ordered.length === 0) return [];
  const count = Math.max(1, Math.ceil(ordered.length * Math.min(1, fraction)));
  return ordered.slice(0, count);
}

export async function resolveRolloutCohort(
  store: ControlPlaneStore,
  target: ConfigRolloutTarget
): Promise<string[]> {
  return resolveBulkOverrideTargets(store, target);
}

export async function createConfigRollout(
  store: ControlPlaneStore,
  req: CreateConfigRolloutRequest,
  actorUserId: string | null,
  nowMs: number
): Promise<ConfigRolloutJob> {
  if (Object.keys(req.override).length === 0) {
    throw new Error('override_empty');
  }
  const cohortUserIds = await resolveRolloutCohort(store, req.target);
  const job: ConfigRolloutJob = {
    id: `cr_${nowMs}`,
    status: 'draft',
    canaryFraction: req.canaryFraction ?? 0.1,
    target: req.target,
    override: req.override,
    replace: req.replace ?? false,
    appliedUserIds: [],
    cohortUserIds,
    actorUserId,
    createdAt: nowMs,
    updatedAt: nowMs,
  };
  await store.upsertConfigRollout(job);
  return job;
}

async function applyToUsers(
  store: ControlPlaneStore,
  userIds: readonly string[],
  override: UserConfigOverrideRequest,
  replace: boolean
): Promise<void> {
  const patch = override as UserConfigOverride;
  for (const userId of userIds) {
    if (replace) {
      await store.setUserConfigOverride(userId, patch);
      continue;
    }
    const existing = (await store.getUserConfigOverride(userId)) ?? {};
    await store.setUserConfigOverride(userId, { ...existing, ...patch });
  }
}

export async function advanceConfigRollout(
  store: ControlPlaneStore,
  id: string,
  req: AdvanceConfigRolloutRequest,
  nowMs: number
): Promise<ConfigRolloutJob> {
  const job = await store.getConfigRollout(id);
  if (!job) throw new Error('not_found');
  if (job.status === 'complete' || job.status === 'cancelled') {
    throw new Error('rollout_closed');
  }

  const promoteAll = req.promoteAll === true;
  const targetFraction = promoteAll
    ? 1
    : Math.max(job.canaryFraction, req.canaryFraction ?? job.canaryFraction);

  const desired = cohortForFraction(job.cohortUserIds, targetFraction);
  const appliedSet = new Set(job.appliedUserIds);
  const toApply = desired.filter((uid) => !appliedSet.has(uid));

  if (toApply.length > 0) {
    await applyToUsers(store, toApply, job.override, job.replace);
  }

  const nextApplied = stableSort([...new Set([...job.appliedUserIds, ...toApply])]);
  const complete = nextApplied.length >= job.cohortUserIds.length || targetFraction >= 1;

  const updated: ConfigRolloutJob = {
    ...job,
    status: complete ? 'complete' : targetFraction < 1 ? 'canary' : 'rolling',
    canaryFraction: targetFraction,
    appliedUserIds: nextApplied,
    updatedAt: nowMs,
  };
  await store.upsertConfigRollout(updated);
  return updated;
}

export async function cancelConfigRollout(
  store: ControlPlaneStore,
  id: string,
  nowMs: number
): Promise<ConfigRolloutJob> {
  const job = await store.getConfigRollout(id);
  if (!job) throw new Error('not_found');
  const updated: ConfigRolloutJob = {
    ...job,
    status: 'cancelled',
    updatedAt: nowMs,
  };
  await store.upsertConfigRollout(updated);
  return updated;
}
