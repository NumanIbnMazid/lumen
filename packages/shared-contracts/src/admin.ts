import { z } from 'zod';
import { PlanRevision } from './plans.js';
import { Count, EpochMs, UsdAmount } from './primitives.js';
import { UsageRollup } from './usage.js';

export const USAGE_ADJUSTMENT_DIRECTIONS = ['bonus', 'usage_reduction'] as const;
export const UsageAdjustmentDirection = z.enum(USAGE_ADJUSTMENT_DIRECTIONS);
export type UsageAdjustmentDirection = z.infer<typeof UsageAdjustmentDirection>;

/** Cumulative admin adjustments for the current billing period. */
export const UsageAdjustmentTotals = z.object({
  bonusMinutes: Count,
  bonusAiCredits: Count,
  reducedMinutes: Count,
  reducedAiCredits: Count,
});
export type UsageAdjustmentTotals = z.infer<typeof UsageAdjustmentTotals>;

export const UsageAdminAdjustment = z.object({
  id: z.string().min(1),
  userId: z.string().min(1),
  periodStart: EpochMs,
  periodEnd: EpochMs,
  direction: UsageAdjustmentDirection,
  minutes: Count,
  aiCredits: Count,
  actorUserId: z.string().min(1).nullable(),
  createdAt: EpochMs,
});
export type UsageAdminAdjustment = z.infer<typeof UsageAdminAdjustment>;

export const AdminUsageAdjustmentRequest = z
  .object({
    direction: UsageAdjustmentDirection,
    minutes: Count.optional(),
    aiCredits: Count.optional(),
  })
  .superRefine((data, ctx) => {
    const minutes = data.minutes ?? 0;
    const aiCredits = data.aiCredits ?? 0;
    if (minutes === 0 && aiCredits === 0) {
      ctx.addIssue({
        code: 'custom',
        message: 'At least one of minutes or aiCredits must be positive',
        path: ['minutes'],
      });
    }
  });
export type AdminUsageAdjustmentRequest = z.infer<typeof AdminUsageAdjustmentRequest>;

export const AdminUsageAdjustmentResponse = z.object({
  ok: z.literal(true),
  adjustment: UsageAdminAdjustment,
  usage: UsageRollup,
  usageAdjustments: UsageAdjustmentTotals,
});
export type AdminUsageAdjustmentResponse = z.infer<typeof AdminUsageAdjustmentResponse>;

export const UpdateGlobalConfigRequest = z.object({
  recapModel: z.string().min(1).optional(),
  chatModel: z.string().min(1).optional(),
  maxSpeakers: z.number().int().min(2).max(20).optional(),
  speakerThreshold: z.number().min(0.6).max(0.95).optional(),
  postMeetingBatchEnabled: z.boolean().optional(),
});
export type UpdateGlobalConfigRequest = z.infer<typeof UpdateGlobalConfigRequest>;

export const CreatePlanRevisionRequest = z.object({
  baseRevisionId: z.string().min(1),
  displayName: z.string().min(1).optional(),
  priceUsd: UsdAmount.optional(),
  includedMinutes: Count.optional(),
  aiCredits: Count.optional(),
  overageUsdPerHour: UsdAmount.optional(),
  concurrencyLimit: z.number().int().positive().optional(),
  isPublic: z.boolean().optional(),
  effectiveFrom: EpochMs.optional(),
  paddlePriceId: z.union([z.string().min(1), z.null()]).optional(),
  /** When forking, set to start a new product line. Omit to keep the same slug (new version). */
  planSlug: z
    .string()
    .min(1)
    .regex(/^[a-z][a-z0-9-]*$/, 'Use lowercase letters, numbers, and hyphens')
    .optional(),
});
export type CreatePlanRevisionRequest = z.infer<typeof CreatePlanRevisionRequest>;

/** In-place update. Pricing fields are rejected when subscribers are pinned to the revision. */
export const UpdatePlanRevisionRequest = z.object({
  displayName: z.string().min(1).optional(),
  priceUsd: UsdAmount.optional(),
  includedMinutes: Count.optional(),
  aiCredits: Count.optional(),
  overageUsdPerHour: UsdAmount.optional(),
  concurrencyLimit: z.number().int().positive().optional(),
  isPublic: z.boolean().optional(),
  paddlePriceId: z.union([z.string().min(1), z.null()]).optional(),
});
export type UpdatePlanRevisionRequest = z.infer<typeof UpdatePlanRevisionRequest>;

export const UpdateUserStatusRequest = z.object({
  status: z.enum(['active', 'suspended', 'deleted']),
});
export type UpdateUserStatusRequest = z.infer<typeof UpdateUserStatusRequest>;

export const UserConfigOverrideRequest = z.object({
  region: z.enum(['eu1', 'eu2', 'us1', 'us2', 'uk', 'au1']).optional(),
  liveAccuracy: z.enum(['standard', 'enhanced']).optional(),
  batchAccuracy: z.enum(['standard', 'enhanced']).optional(),
  transcriptLatency: z.enum(['speed', 'balanced', 'accuracy']).optional(),
});
export type UserConfigOverrideRequest = z.infer<typeof UserConfigOverrideRequest>;

export const TrialClaimRequest = z.object({
  deviceFingerprint: z.string().min(8).max(256),
});
export type TrialClaimRequest = z.infer<typeof TrialClaimRequest>;

export const PublicPlansResponse = z.object({
  plans: z.array(PlanRevision),
});
export type PublicPlansResponse = z.infer<typeof PublicPlansResponse>;

export const CheckoutConfigResponse = z.object({
  paddleClientToken: z.string().nullable(),
  paddleEnvironment: z.enum(['sandbox', 'production']),
  /** Set this URL as Paddle → Checkout → Default payment link. */
  defaultCheckoutUrl: z.string().url(),
  prices: z.array(
    z.object({
      planSlug: z.string(),
      revisionId: z.string(),
      paddlePriceId: z.string().nullable(),
    })
  ),
});
export type CheckoutConfigResponse = z.infer<typeof CheckoutConfigResponse>;
