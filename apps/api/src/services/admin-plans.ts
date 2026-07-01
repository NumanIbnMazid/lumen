import { mergeTechnicalProfile } from '@lumen/billing-core';
import type {
  CreatePlanRevisionRequest,
  PlanRevision,
  UpdatePlanRevisionRequest,
} from '@lumen/shared-contracts';
import type { ControlPlaneStore } from '../db/port.js';

const PRICING_FIELDS = [
  'priceUsd',
  'includedMinutes',
  'aiCredits',
  'overageUsdPerHour',
  'concurrencyLimit',
] as const;

type PricingField = (typeof PRICING_FIELDS)[number];

async function subscriberCount(store: ControlPlaneStore, revisionId: string): Promise<number> {
  const subs = await store.listSubscriptions();
  return subs.filter((s) => s.planRevisionId === revisionId).length;
}

export async function createPlanRevisionFromBase(
  store: ControlPlaneStore,
  req: CreatePlanRevisionRequest
): Promise<PlanRevision> {
  const base = await store.getPlanRevision(req.baseRevisionId);
  if (!base) throw new Error('base_revision_not_found');

  const planSlug = req.planSlug?.trim() || base.planSlug;
  const siblings = (await store.listPlanRevisions()).filter((p) => p.planSlug === planSlug);
  const nextVersion = Math.max(...siblings.map((p) => p.version), 0) + 1;
  const id = `rev_${planSlug}_${nextVersion}`;

  const revision: PlanRevision = {
    ...base,
    id,
    planSlug,
    version: nextVersion,
    displayName: req.displayName ?? base.displayName,
    priceUsd: req.priceUsd ?? base.priceUsd,
    includedMinutes: req.includedMinutes ?? base.includedMinutes,
    aiCredits: req.aiCredits ?? base.aiCredits,
    overageUsdPerHour: req.overageUsdPerHour ?? base.overageUsdPerHour,
    concurrencyLimit: req.concurrencyLimit ?? base.concurrencyLimit,
    isPublic: req.isPublic ?? base.isPublic,
    effectiveFrom: req.effectiveFrom ?? Date.now(),
    paddlePriceId: req.paddlePriceId !== undefined ? req.paddlePriceId : null,
    technical: mergeTechnicalProfile(base.technical, req.technical),
  };

  await store.upsertPlanRevision(revision);
  return revision;
}

export class PlanRevisionUpdateError extends Error {
  constructor(
    readonly code: 'not_found' | 'pricing_locked',
    message: string
  ) {
    super(message);
  }
}

export async function updatePlanRevision(
  store: ControlPlaneStore,
  id: string,
  req: UpdatePlanRevisionRequest
): Promise<{ revision: PlanRevision; subscriberCount: number }> {
  const existing = await store.getPlanRevision(id);
  if (!existing) throw new PlanRevisionUpdateError('not_found', 'plan revision not found');

  const pinned = await subscriberCount(store, id);
  if (pinned > 0) {
    for (const field of PRICING_FIELDS) {
      const next = req[field];
      if (next !== undefined && next !== existing[field]) {
        throw new PlanRevisionUpdateError(
          'pricing_locked',
          'pricing fields are locked while subscribers are pinned — fork a new revision instead'
        );
      }
    }
  }

  const revision: PlanRevision = {
    ...existing,
    ...(req.displayName !== undefined ? { displayName: req.displayName } : {}),
    ...(req.priceUsd !== undefined ? { priceUsd: req.priceUsd } : {}),
    ...(req.includedMinutes !== undefined ? { includedMinutes: req.includedMinutes } : {}),
    ...(req.aiCredits !== undefined ? { aiCredits: req.aiCredits } : {}),
    ...(req.overageUsdPerHour !== undefined ? { overageUsdPerHour: req.overageUsdPerHour } : {}),
    ...(req.concurrencyLimit !== undefined ? { concurrencyLimit: req.concurrencyLimit } : {}),
    ...(req.isPublic !== undefined ? { isPublic: req.isPublic } : {}),
    ...(req.paddlePriceId !== undefined ? { paddlePriceId: req.paddlePriceId } : {}),
    ...(req.technical !== undefined
      ? { technical: mergeTechnicalProfile(existing.technical, req.technical) }
      : {}),
  };

  await store.upsertPlanRevision(revision);
  return { revision, subscriberCount: pinned };
}

export function planRevisionPricingLocked(subscriberCount: number): boolean {
  return subscriberCount > 0;
}

export type { PricingField };
