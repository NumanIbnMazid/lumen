import {
  effectiveAiCreditsUsed,
  effectiveMinutesUsed,
  validateUsageAdjustment,
} from '@lumen/billing-core';
import type {
  AdminUsageAdjustmentRequest,
  AdminUsageAdjustmentResponse,
  UsageAdjustmentTotals,
  UsageRollup,
} from '@lumen/shared-contracts';
import type { ControlPlaneStore } from '../db/port.js';
import { isPersistableUserId } from '../db/user-id.js';

export function withEffectiveUsage(raw: UsageRollup, totals: UsageAdjustmentTotals): UsageRollup {
  return {
    ...raw,
    minutesUsed: effectiveMinutesUsed(raw.minutesUsed, totals),
    aiCreditsUsed: effectiveAiCreditsUsed(raw.aiCreditsUsed, totals),
  };
}

export async function resolveEffectiveUsage(
  store: ControlPlaneStore,
  userId: string
): Promise<{ raw: UsageRollup; effective: UsageRollup; adjustments: UsageAdjustmentTotals }> {
  const raw = await store.getUsageRollup(userId);
  const adjustments = await store.getUsageAdjustmentTotals(userId, raw.periodStart, raw.periodEnd);
  return { raw, effective: withEffectiveUsage(raw, adjustments), adjustments };
}

export async function applyAdminUsageAdjustment(
  store: ControlPlaneStore,
  userId: string,
  body: AdminUsageAdjustmentRequest,
  actorUserId: string | null,
  _nowMs: number
): Promise<
  | { ok: true; response: AdminUsageAdjustmentResponse }
  | { ok: false; error: string; status: number }
> {
  const minutes = body.minutes ?? 0;
  const aiCredits = body.aiCredits ?? 0;
  const { raw, adjustments } = await resolveEffectiveUsage(store, userId);

  const validationError = validateUsageAdjustment({
    direction: body.direction,
    minutes,
    aiCredits,
    minutesUsed: raw.minutesUsed,
    aiCreditsUsed: raw.aiCreditsUsed,
    existingTotals: adjustments,
  });
  if (validationError) {
    const status = validationError.startsWith('reduction_') ? 409 : 400;
    return { ok: false, error: validationError, status };
  }

  const adjustment = await store.recordUsageAdjustment({
    userId,
    periodStart: raw.periodStart,
    periodEnd: raw.periodEnd,
    direction: body.direction,
    minutes,
    aiCredits,
    actorUserId: actorUserId && isPersistableUserId(actorUserId) ? actorUserId : null,
  });

  const nextAdjustments = await store.getUsageAdjustmentTotals(
    userId,
    raw.periodStart,
    raw.periodEnd
  );

  return {
    ok: true,
    response: {
      ok: true,
      adjustment,
      usage: withEffectiveUsage(raw, nextAdjustments),
      usageAdjustments: nextAdjustments,
    },
  };
}
