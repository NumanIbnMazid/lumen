import { z } from 'zod';
import { SonioxEndpointing } from './config.js';
import { PlanRevision } from './plans.js';
import {
  AccuracyMode,
  Count,
  EpochMs,
  SpeechmaticsRegion,
  TranscriptLatencyMode,
  UsdAmount,
} from './primitives.js';
import { ProviderRateCard } from './providers.js';
import { UsageRollup } from './usage.js';
import { VendorId } from './vendor-routing.js';

/** Create a missing live price; existing cards are never overwritten by this request. */
export const CreateLiveRateCardRequest = ProviderRateCard.pick({
  provider: true,
  unitCostUsd: true,
})
  .extend({
    sku: z.enum(['rt_standard', 'rt_enhanced']),
    unit: z.literal('hour'),
    source: z.string().trim().min(1).max(2048),
    verified: z.literal(true),
  })
  .strict();
export type CreateLiveRateCardRequest = z.infer<typeof CreateLiveRateCardRequest>;

/** Partial update for a managed field policy (value, lock, allowed set). */
function managedFieldUpdate<T extends z.ZodTypeAny>(schema: T) {
  return z
    .object({
      value: schema.optional(),
      locked: z.boolean().optional(),
      allowed: z.array(schema).optional(),
    })
    .optional();
}

/** Patch for plan technical profile — merged onto the base revision profile. */
export const PlanTechnicalProfileUpdate = z.object({
  region: managedFieldUpdate(SpeechmaticsRegion),
  liveAccuracy: managedFieldUpdate(AccuracyMode),
  batchAccuracy: managedFieldUpdate(AccuracyMode),
  transcriptLatency: managedFieldUpdate(TranscriptLatencyMode),
  recapModel: z.string().min(1).optional(),
  chatModel: z.string().min(1).optional(),
  maxSpeakers: z.number().int().min(2).max(20).optional(),
  speakerThreshold: z.number().min(0.6).max(0.95).optional(),
  acousticMatchThreshold: z.number().min(0.35).max(0.9).optional(),
  localContextAdvanceMs: z.number().int().min(2_000).max(8_000).optional(),
  speakerIdentitySource: z.enum(['vendor', 'local']).optional(),
  sonioxEndpointing: SonioxEndpointing.optional(),
  postMeetingBatchEnabled: z.boolean().optional(),
});
export type PlanTechnicalProfileUpdate = z.infer<typeof PlanTechnicalProfileUpdate>;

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
  acousticMatchThreshold: z.number().min(0.35).max(0.9).optional(),
  localContextAdvanceMs: z.number().int().min(2_000).max(8_000).optional(),
  /** Null clears this override; omission leaves it unchanged. */
  speakerIdentitySource: z.enum(['vendor', 'local']).nullable().optional(),
  sonioxEndpointing: SonioxEndpointing.optional(),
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
  technical: PlanTechnicalProfileUpdate.optional(),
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
  technical: PlanTechnicalProfileUpdate.optional(),
});
export type UpdatePlanRevisionRequest = z.infer<typeof UpdatePlanRevisionRequest>;

export const UpdateUserStatusRequest = z.object({
  status: z.enum(['active', 'suspended', 'deleted']),
});
export type UpdateUserStatusRequest = z.infer<typeof UpdateUserStatusRequest>;

/** Admin toggle for a user's bring-your-own-key permission. */
export const UpdateUserByokRequest = z.object({
  enabled: z.boolean(),
});
export type UpdateUserByokRequest = z.infer<typeof UpdateUserByokRequest>;

export const UserConfigOverrideRequest = z.object({
  region: SpeechmaticsRegion.optional(),
  liveAccuracy: AccuracyMode.optional(),
  batchAccuracy: AccuracyMode.optional(),
  transcriptLatency: TranscriptLatencyMode.optional(),
  /** Admin-only scalars — bypass plan/global defaults when set. */
  recapModel: z.string().min(1).optional(),
  chatModel: z.string().min(1).optional(),
  maxSpeakers: z.number().int().min(2).max(20).optional(),
  speakerThreshold: z.number().min(0.6).max(0.95).optional(),
  acousticMatchThreshold: z.number().min(0.35).max(0.9).optional(),
  localContextAdvanceMs: z.number().int().min(2_000).max(8_000).optional(),
  /** Null clears this override; omission leaves it unchanged. */
  speakerIdentitySource: z.enum(['vendor', 'local']).nullable().optional(),
  postMeetingBatchEnabled: z.boolean().optional(),
});
export type UserConfigOverrideRequest = z.infer<typeof UserConfigOverrideRequest>;

export const BulkUserConfigOverrideRequest = z
  .object({
    userIds: z.array(z.string().min(1)).min(1).max(500).optional(),
    planRevisionId: z.string().min(1).optional(),
    planSlug: z.string().min(1).optional(),
    override: UserConfigOverrideRequest,
    /** When true, clears existing overrides before applying (default: merge). */
    replace: z.boolean().optional(),
  })
  .superRefine((data, ctx) => {
    const hasTarget =
      (data.userIds?.length ?? 0) > 0 || data.planRevisionId !== undefined || data.planSlug;
    if (!hasTarget) {
      ctx.addIssue({
        code: 'custom',
        message: 'Provide userIds, planRevisionId, or planSlug',
        path: ['userIds'],
      });
    }
    if (Object.keys(data.override).length === 0) {
      ctx.addIssue({
        code: 'custom',
        message: 'override must include at least one field',
        path: ['override'],
      });
    }
  });
export type BulkUserConfigOverrideRequest = z.infer<typeof BulkUserConfigOverrideRequest>;

export const BulkUserConfigOverrideResponse = z.object({
  ok: z.literal(true),
  updatedCount: Count,
  userIds: z.array(z.string()),
});
export type BulkUserConfigOverrideResponse = z.infer<typeof BulkUserConfigOverrideResponse>;

/** Platform-wide vendor usage snapshot for the admin Vendor Ops page. */
export const VendorUsageKindBreakdown = z.object({
  kind: z.string(),
  provider: VendorId,
  channel: z.string().optional(),
  label: z.string().optional(),
  eventCount: Count,
  billableSeconds: Count,
  inTokens: Count,
  outTokens: Count,
  estCostUsd: UsdAmount,
});
export type VendorUsageKindBreakdown = z.infer<typeof VendorUsageKindBreakdown>;

export const VendorUsageProviderSummary = z.object({
  provider: VendorId,
  estCostUsd: UsdAmount,
  billableHours: z.number().nonnegative(),
  inTokens: Count,
  outTokens: Count,
  eventCount: Count,
});
export type VendorUsageProviderSummary = z.infer<typeof VendorUsageProviderSummary>;

export const VendorBillingCycleRow = z.object({
  userId: z.string().min(1),
  email: z.string().nullable(),
  planRevisionId: z.string().min(1),
  planDisplayName: z.string(),
  status: z.string(),
  currentPeriodEnd: EpochMs,
  priceUsd: UsdAmount,
});
export type VendorBillingCycleRow = z.infer<typeof VendorBillingCycleRow>;

export const VendorUsageSummary = z.object({
  periodStart: EpochMs,
  periodEnd: EpochMs,
  generatedAt: EpochMs,
  byKind: z.array(VendorUsageKindBreakdown),
  byProvider: z.array(VendorUsageProviderSummary),
  activeSubscriptions: z.array(VendorBillingCycleRow),
  totalEstCostUsd: UsdAmount,
  note: z.string(),
});
export type VendorUsageSummary = z.infer<typeof VendorUsageSummary>;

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
