import type { UserConfigOverride } from '@lumen/billing-core';
import type {
  BulkUserConfigOverrideRequest,
  UserConfigOverrideRequest,
} from '@lumen/shared-contracts';
import type { ControlPlaneStore } from '../db/port.js';

export async function resolveBulkOverrideTargets(
  store: ControlPlaneStore,
  req: Pick<BulkUserConfigOverrideRequest, 'userIds' | 'planRevisionId' | 'planSlug'>
): Promise<string[]> {
  const ids = new Set<string>(req.userIds ?? []);

  if (req.planRevisionId) {
    const subs = await store.listSubscriptions();
    for (const s of subs) {
      if (s.planRevisionId === req.planRevisionId) ids.add(s.userId);
    }
  }

  if (req.planSlug) {
    const [subs, plans] = await Promise.all([store.listSubscriptions(), store.listPlanRevisions()]);
    const revisionIds = new Set(plans.filter((p) => p.planSlug === req.planSlug).map((p) => p.id));
    for (const s of subs) {
      if (revisionIds.has(s.planRevisionId)) ids.add(s.userId);
    }
  }

  return [...ids];
}

export async function applyBulkUserConfigOverride(
  store: ControlPlaneStore,
  req: BulkUserConfigOverrideRequest
): Promise<{ updatedCount: number; userIds: string[] }> {
  const userIds = await resolveBulkOverrideTargets(store, req);
  const patch = req.override as UserConfigOverride;

  for (const userId of userIds) {
    if (req.replace) {
      await store.setUserConfigOverride(userId, patch);
      continue;
    }
    const existing = (await store.getUserConfigOverride(userId)) ?? {};
    await store.setUserConfigOverride(userId, { ...existing, ...patch });
  }

  return { updatedCount: userIds.length, userIds };
}

export function mergeUserConfigOverridePatch(
  existing: UserConfigOverride | null,
  patch: UserConfigOverrideRequest
): UserConfigOverride {
  const out: UserConfigOverride = { ...(existing ?? {}) };
  if (patch.region !== undefined) out.region = patch.region;
  if (patch.liveAccuracy !== undefined) out.liveAccuracy = patch.liveAccuracy;
  if (patch.batchAccuracy !== undefined) out.batchAccuracy = patch.batchAccuracy;
  if (patch.transcriptLatency !== undefined) out.transcriptLatency = patch.transcriptLatency;
  if (patch.recapModel !== undefined) out.recapModel = patch.recapModel;
  if (patch.chatModel !== undefined) out.chatModel = patch.chatModel;
  if (patch.maxSpeakers !== undefined) out.maxSpeakers = patch.maxSpeakers;
  if (patch.speakerThreshold !== undefined) out.speakerThreshold = patch.speakerThreshold;
  if (patch.acousticMatchThreshold !== undefined) {
    out.acousticMatchThreshold = patch.acousticMatchThreshold;
  }
  if (patch.localContextAdvanceMs !== undefined) {
    out.localContextAdvanceMs = patch.localContextAdvanceMs;
  }
  if (patch.speakerIdentitySource !== undefined) {
    out.speakerIdentitySource = patch.speakerIdentitySource;
  }
  if (patch.postMeetingBatchEnabled !== undefined) {
    out.postMeetingBatchEnabled = patch.postMeetingBatchEnabled;
  }
  return out;
}
