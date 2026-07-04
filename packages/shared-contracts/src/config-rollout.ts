import { z } from 'zod';
import { UserConfigOverrideRequest } from './admin.js';
import { EpochMs } from './primitives.js';

export const CONFIG_ROLLOUT_STATUSES = [
  'draft',
  'canary',
  'rolling',
  'complete',
  'cancelled',
] as const;
export const ConfigRolloutStatus = z.enum(CONFIG_ROLLOUT_STATUSES);
export type ConfigRolloutStatus = z.infer<typeof ConfigRolloutStatus>;

export const ConfigRolloutTarget = z
  .object({
    userIds: z.array(z.string().min(1)).max(500).optional(),
    planRevisionId: z.string().min(1).optional(),
    planSlug: z.string().min(1).optional(),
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
  });
export type ConfigRolloutTarget = z.infer<typeof ConfigRolloutTarget>;

export const ConfigRolloutJob = z.object({
  id: z.string().min(1),
  status: ConfigRolloutStatus,
  /** Fraction of cohort that should receive the override (0..1). */
  canaryFraction: z.number().min(0).max(1),
  target: ConfigRolloutTarget,
  override: UserConfigOverrideRequest,
  replace: z.boolean(),
  appliedUserIds: z.array(z.string()),
  cohortUserIds: z.array(z.string()),
  actorUserId: z.string().nullable(),
  createdAt: EpochMs,
  updatedAt: EpochMs,
});
export type ConfigRolloutJob = z.infer<typeof ConfigRolloutJob>;

export const CreateConfigRolloutRequest = z.object({
  target: ConfigRolloutTarget,
  override: UserConfigOverrideRequest,
  replace: z.boolean().optional(),
  /** Initial canary fraction (default 0.1 = 10%). */
  canaryFraction: z.number().min(0).max(1).optional(),
});
export type CreateConfigRolloutRequest = z.infer<typeof CreateConfigRolloutRequest>;

export const AdvanceConfigRolloutRequest = z.object({
  /** New target fraction (must be >= current). Omit to promote remaining cohort. */
  canaryFraction: z.number().min(0).max(1).optional(),
  /** When true, apply to entire remaining cohort and mark complete. */
  promoteAll: z.boolean().optional(),
});
export type AdvanceConfigRolloutRequest = z.infer<typeof AdvanceConfigRolloutRequest>;
