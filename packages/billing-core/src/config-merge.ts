import { DEFAULT_SONIOX_ENDPOINTING } from '@lumen/shared-contracts';
import type {
  AccuracyFieldPolicy,
  AccuracyMode,
  EffectiveManagedConfig,
  LatencyFieldPolicy,
  PlanTechnicalProfile,
  RegionFieldPolicy,
  SonioxEndpointing,
  SpeechmaticsRegion,
  TranscriptLatencyMode,
} from '@lumen/shared-contracts';

/**
 * Resolves the effective managed config delivered to a desktop client:
 *
 *   global app_config  <-  plan revision technical profile  <-  per-user override
 *
 * Locks are honoured: a user override is only applied when the field is NOT
 * locked AND the chosen value is in the policy's `allowed` set (when present).
 * Vendor secrets never appear here.
 */

/** Org-wide scalar defaults an admin may set; absent fields fall through to plan. */
export interface GlobalConfigDefaults {
  recapModel?: string;
  chatModel?: string;
  maxSpeakers?: number;
  speakerThreshold?: number;
  acousticMatchThreshold?: number;
  localContextAdvanceMs?: number;
  speakerIdentitySource?: 'vendor' | 'local';
  sonioxEndpointing?: SonioxEndpointing;
  postMeetingBatchEnabled?: boolean;
}

/** A user's chosen values for unlocked, user-adjustable fields plus admin overrides. */
export interface UserConfigOverride {
  region?: SpeechmaticsRegion;
  liveAccuracy?: AccuracyMode;
  batchAccuracy?: AccuracyMode;
  transcriptLatency?: TranscriptLatencyMode;
  recapModel?: string;
  chatModel?: string;
  maxSpeakers?: number;
  speakerThreshold?: number;
  acousticMatchThreshold?: number;
  localContextAdvanceMs?: number;
  speakerIdentitySource?: 'vendor' | 'local';
  postMeetingBatchEnabled?: boolean;
}

function applyPolicyOverride<P extends { value: V; locked: boolean; allowed?: V[] | undefined }, V>(
  policy: P,
  chosen: V | undefined
): P {
  if (chosen === undefined || policy.locked) return policy;
  if (policy.allowed && !policy.allowed.includes(chosen)) return policy;
  return { ...policy, value: chosen };
}

export function mergeEffectiveConfig(args: {
  plan: PlanTechnicalProfile;
  global?: GlobalConfigDefaults;
  userOverride?: UserConfigOverride;
}): EffectiveManagedConfig {
  const { plan } = args;
  const global = args.global ?? {};
  const override = args.userOverride ?? {};

  const region: RegionFieldPolicy = applyPolicyOverride(plan.region, override.region);
  const liveAccuracy: AccuracyFieldPolicy = applyPolicyOverride(
    plan.liveAccuracy,
    override.liveAccuracy
  );
  const batchAccuracy: AccuracyFieldPolicy = applyPolicyOverride(
    plan.batchAccuracy,
    override.batchAccuracy
  );
  const transcriptLatency: LatencyFieldPolicy = applyPolicyOverride(
    plan.transcriptLatency,
    override.transcriptLatency
  );

  return {
    region,
    liveAccuracy,
    batchAccuracy,
    transcriptLatency,
    recapModel: override.recapModel ?? global.recapModel ?? plan.recapModel,
    chatModel: override.chatModel ?? global.chatModel ?? plan.chatModel,
    maxSpeakers: override.maxSpeakers ?? global.maxSpeakers ?? plan.maxSpeakers,
    speakerThreshold: override.speakerThreshold ?? global.speakerThreshold ?? plan.speakerThreshold,
    acousticMatchThreshold:
      override.acousticMatchThreshold ??
      global.acousticMatchThreshold ??
      plan.acousticMatchThreshold ??
      // LUM-0071/0073: WeSpeaker ResNet34-LM floor (was 0.70 for CAM++, which
      // gated the whole acoustic identity layer off). Field-verified 2026-07-11.
      0.45,
    localContextAdvanceMs:
      override.localContextAdvanceMs ??
      global.localContextAdvanceMs ??
      plan.localContextAdvanceMs ??
      4_000,
    speakerIdentitySource:
      override.speakerIdentitySource ??
      global.speakerIdentitySource ??
      plan.speakerIdentitySource ??
      // LUM-0075: local-first cleared the real-vendor DER gate. Vendor remains
      // available as an explicit global/plan/user rollback.
      'local',
    sonioxEndpointing: global.sonioxEndpointing ??
      plan.sonioxEndpointing ?? { ...DEFAULT_SONIOX_ENDPOINTING },
    postMeetingBatchEnabled:
      override.postMeetingBatchEnabled ??
      global.postMeetingBatchEnabled ??
      plan.postMeetingBatchEnabled ??
      false,
  };
}
