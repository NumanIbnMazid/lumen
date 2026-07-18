import type { PlanTechnicalProfile, PlanTechnicalProfileUpdate } from '@lumen/shared-contracts';

/** Deep-merge a partial technical profile patch onto a base plan profile. */
export function mergeTechnicalProfile(
  base: PlanTechnicalProfile,
  patch?: PlanTechnicalProfileUpdate
): PlanTechnicalProfile {
  if (!patch) return base;

  const region = { ...base.region };
  if (patch.region?.value !== undefined) region.value = patch.region.value;
  if (patch.region?.locked !== undefined) region.locked = patch.region.locked;
  if (patch.region?.allowed !== undefined) region.allowed = patch.region.allowed;

  const liveAccuracy = { ...base.liveAccuracy };
  if (patch.liveAccuracy?.value !== undefined) liveAccuracy.value = patch.liveAccuracy.value;
  if (patch.liveAccuracy?.locked !== undefined) liveAccuracy.locked = patch.liveAccuracy.locked;
  if (patch.liveAccuracy?.allowed !== undefined) liveAccuracy.allowed = patch.liveAccuracy.allowed;

  const batchAccuracy = { ...base.batchAccuracy };
  if (patch.batchAccuracy?.value !== undefined) batchAccuracy.value = patch.batchAccuracy.value;
  if (patch.batchAccuracy?.locked !== undefined) batchAccuracy.locked = patch.batchAccuracy.locked;
  if (patch.batchAccuracy?.allowed !== undefined)
    batchAccuracy.allowed = patch.batchAccuracy.allowed;

  const transcriptLatency = { ...base.transcriptLatency };
  if (patch.transcriptLatency?.value !== undefined) {
    transcriptLatency.value = patch.transcriptLatency.value;
  }
  if (patch.transcriptLatency?.locked !== undefined) {
    transcriptLatency.locked = patch.transcriptLatency.locked;
  }
  if (patch.transcriptLatency?.allowed !== undefined) {
    transcriptLatency.allowed = patch.transcriptLatency.allowed;
  }

  return {
    region,
    liveAccuracy,
    batchAccuracy,
    transcriptLatency,
    recapModel: patch.recapModel ?? base.recapModel,
    chatModel: patch.chatModel ?? base.chatModel,
    maxSpeakers: patch.maxSpeakers ?? base.maxSpeakers,
    speakerThreshold: patch.speakerThreshold ?? base.speakerThreshold,
    acousticMatchThreshold: patch.acousticMatchThreshold ?? base.acousticMatchThreshold,
    localContextAdvanceMs: patch.localContextAdvanceMs ?? base.localContextAdvanceMs,
    speakerIdentitySource: patch.speakerIdentitySource ?? base.speakerIdentitySource,
    sonioxEndpointing: patch.sonioxEndpointing ?? base.sonioxEndpointing,
    postMeetingBatchEnabled: patch.postMeetingBatchEnabled ?? base.postMeetingBatchEnabled,
  };
}
