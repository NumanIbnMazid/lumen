import { revisionTechnicalMarginDelta } from '@lumen/billing-core';
import { formatPercent, formatUsd } from '@lumen/pricing-presentation';
import type {
  PlanRevision,
  PlanTechnicalProfile,
  PlanTechnicalProfileUpdate,
  ProviderRateCard,
} from '@lumen/shared-contracts';
import { useMemo } from 'react';
import { ModelSelectField } from '../config/ModelSelectField.js';
import { Badge } from '../ui/Badge.js';
import { Checkbox, FormField, Input, Select } from '../ui/FormField.js';

export type PlanTechnicalDraft = {
  region: string;
  regionLocked: boolean;
  liveAccuracy: string;
  liveAccuracyLocked: boolean;
  batchAccuracy: string;
  batchAccuracyLocked: boolean;
  transcriptLatency: string;
  transcriptLatencyLocked: boolean;
  recapModel: string;
  chatModel: string;
  maxSpeakers: string;
  speakerThreshold: string;
  acousticMatchThreshold: string;
  localContextAdvanceMs: string;
  speakerIdentitySource: string;
  sonioxEndpointingEnabled: boolean;
  sonioxEndpointLatencyAdjustmentLevel: string;
  sonioxEndpointSensitivity: string;
  sonioxEndpointMaxDelayMs: string;
  postMeetingBatchEnabled: boolean;
};

export function technicalDraftFromPlan(plan: PlanRevision): PlanTechnicalDraft {
  const t = plan.technical;
  return {
    region: t.region.value,
    regionLocked: t.region.locked,
    liveAccuracy: t.liveAccuracy.value,
    liveAccuracyLocked: t.liveAccuracy.locked,
    batchAccuracy: t.batchAccuracy.value,
    batchAccuracyLocked: t.batchAccuracy.locked,
    transcriptLatency: t.transcriptLatency.value,
    transcriptLatencyLocked: t.transcriptLatency.locked,
    recapModel: t.recapModel,
    chatModel: t.chatModel,
    maxSpeakers: String(t.maxSpeakers),
    speakerThreshold: String(t.speakerThreshold),
    acousticMatchThreshold: String(t.acousticMatchThreshold),
    localContextAdvanceMs: String(t.localContextAdvanceMs),
    speakerIdentitySource: t.speakerIdentitySource,
    sonioxEndpointingEnabled: t.sonioxEndpointing.enabled,
    sonioxEndpointLatencyAdjustmentLevel: String(t.sonioxEndpointing.latencyAdjustmentLevel),
    sonioxEndpointSensitivity: String(t.sonioxEndpointing.sensitivity),
    sonioxEndpointMaxDelayMs: String(t.sonioxEndpointing.maxDelayMs),
    postMeetingBatchEnabled: t.postMeetingBatchEnabled,
  };
}

export function technicalProfileFromDraft(draft: PlanTechnicalDraft): PlanTechnicalProfile {
  const accuracyAllowed = ['standard', 'enhanced'] as const;
  const latencyAllowed = ['speed', 'balanced', 'accuracy'] as const;
  return {
    region: {
      value: draft.region as PlanTechnicalProfile['region']['value'],
      locked: draft.regionLocked,
    },
    liveAccuracy: {
      value: draft.liveAccuracy as PlanTechnicalProfile['liveAccuracy']['value'],
      locked: draft.liveAccuracyLocked,
      allowed: draft.liveAccuracyLocked ? undefined : [...accuracyAllowed],
    },
    batchAccuracy: {
      value: draft.batchAccuracy as PlanTechnicalProfile['batchAccuracy']['value'],
      locked: draft.batchAccuracyLocked,
      allowed: draft.batchAccuracyLocked ? undefined : [...accuracyAllowed],
    },
    transcriptLatency: {
      value: draft.transcriptLatency as PlanTechnicalProfile['transcriptLatency']['value'],
      locked: draft.transcriptLatencyLocked,
      allowed: draft.transcriptLatencyLocked ? undefined : [...latencyAllowed],
    },
    recapModel: draft.recapModel.trim(),
    chatModel: draft.chatModel.trim(),
    maxSpeakers: Number(draft.maxSpeakers),
    speakerThreshold: Number(draft.speakerThreshold),
    acousticMatchThreshold: Number(draft.acousticMatchThreshold),
    localContextAdvanceMs: Number(draft.localContextAdvanceMs),
    speakerIdentitySource:
      draft.speakerIdentitySource as PlanTechnicalProfile['speakerIdentitySource'],
    sonioxEndpointing: {
      enabled: draft.sonioxEndpointingEnabled,
      latencyAdjustmentLevel: Number(draft.sonioxEndpointLatencyAdjustmentLevel),
      sensitivity: Number(draft.sonioxEndpointSensitivity),
      maxDelayMs: Number(draft.sonioxEndpointMaxDelayMs),
    },
    postMeetingBatchEnabled: draft.postMeetingBatchEnabled,
  };
}

export function technicalUpdateFromDraft(
  base: PlanTechnicalProfile,
  draft: PlanTechnicalDraft
): PlanTechnicalProfileUpdate {
  const next = technicalProfileFromDraft(draft);
  const patch: PlanTechnicalProfileUpdate = {};
  if (next.region.value !== base.region.value || next.region.locked !== base.region.locked) {
    patch.region = { value: next.region.value, locked: next.region.locked };
  }
  if (
    next.liveAccuracy.value !== base.liveAccuracy.value ||
    next.liveAccuracy.locked !== base.liveAccuracy.locked
  ) {
    patch.liveAccuracy = { value: next.liveAccuracy.value, locked: next.liveAccuracy.locked };
  }
  if (
    next.batchAccuracy.value !== base.batchAccuracy.value ||
    next.batchAccuracy.locked !== base.batchAccuracy.locked
  ) {
    patch.batchAccuracy = { value: next.batchAccuracy.value, locked: next.batchAccuracy.locked };
  }
  if (
    next.transcriptLatency.value !== base.transcriptLatency.value ||
    next.transcriptLatency.locked !== base.transcriptLatency.locked
  ) {
    patch.transcriptLatency = {
      value: next.transcriptLatency.value,
      locked: next.transcriptLatency.locked,
    };
  }
  if (next.recapModel !== base.recapModel) patch.recapModel = next.recapModel;
  if (next.chatModel !== base.chatModel) patch.chatModel = next.chatModel;
  if (next.maxSpeakers !== base.maxSpeakers) patch.maxSpeakers = next.maxSpeakers;
  if (next.speakerThreshold !== base.speakerThreshold)
    patch.speakerThreshold = next.speakerThreshold;
  if (next.acousticMatchThreshold !== base.acousticMatchThreshold)
    patch.acousticMatchThreshold = next.acousticMatchThreshold;
  if (next.localContextAdvanceMs !== base.localContextAdvanceMs) {
    patch.localContextAdvanceMs = next.localContextAdvanceMs;
  }
  if (next.speakerIdentitySource !== base.speakerIdentitySource)
    patch.speakerIdentitySource = next.speakerIdentitySource;
  if (
    next.sonioxEndpointing.enabled !== base.sonioxEndpointing.enabled ||
    next.sonioxEndpointing.latencyAdjustmentLevel !==
      base.sonioxEndpointing.latencyAdjustmentLevel ||
    next.sonioxEndpointing.sensitivity !== base.sonioxEndpointing.sensitivity ||
    next.sonioxEndpointing.maxDelayMs !== base.sonioxEndpointing.maxDelayMs
  ) {
    patch.sonioxEndpointing = next.sonioxEndpointing;
  }
  if (next.postMeetingBatchEnabled !== base.postMeetingBatchEnabled) {
    patch.postMeetingBatchEnabled = next.postMeetingBatchEnabled;
  }
  return patch;
}

export function PlanTechnicalProfileEditor({
  draft,
  onChange,
  rateCards,
  basePlan,
  pricingDraft,
}: {
  draft: PlanTechnicalDraft;
  onChange: (next: PlanTechnicalDraft) => void;
  rateCards: ProviderRateCard[];
  basePlan: PlanRevision;
  pricingDraft: { priceUsd: string; includedMinutes: string; aiCredits: string };
}) {
  const marginImpact = useMemo(() => {
    const revision: PlanRevision = {
      ...basePlan,
      priceUsd: pricingDraft.priceUsd !== '' ? Number(pricingDraft.priceUsd) : basePlan.priceUsd,
      includedMinutes:
        pricingDraft.includedMinutes !== ''
          ? Number(pricingDraft.includedMinutes)
          : basePlan.includedMinutes,
      aiCredits:
        pricingDraft.aiCredits !== '' ? Number(pricingDraft.aiCredits) : basePlan.aiCredits,
    };
    const technicalAfter = technicalProfileFromDraft(draft);
    try {
      return revisionTechnicalMarginDelta(revision, technicalAfter, rateCards);
    } catch {
      return null;
    }
  }, [basePlan, draft, pricingDraft, rateCards]);

  const set = (partial: Partial<PlanTechnicalDraft>) => onChange({ ...draft, ...partial });

  const REGIONS = ['eu1', 'eu2', 'us1', 'us2', 'uk', 'au1'] as const;

  return (
    <div className="mt-6 border-t border-slate-200 pt-6">
      <div className="mb-4">
        <h3 className="text-sm font-semibold text-slate-900">Technical profile</h3>
        <p className="mt-1 text-xs text-slate-500">
          STT settings use the Speechmatics catalogue today; LLM models map to AssemblyAI gateway
          SKUs. Future vendors plug in via rate cards — no plan schema change required.
        </p>
      </div>

      {marginImpact ? (
        <div
          className={`mb-4 rounded-lg px-3 py-2 text-xs ${
            marginImpact.marginDeltaFraction < -0.05
              ? 'bg-amber-50 text-amber-900 ring-1 ring-amber-200'
              : marginImpact.marginDeltaFraction > 0.01
                ? 'bg-emerald-50 text-emerald-900 ring-1 ring-emerald-200'
                : 'bg-slate-50 text-slate-700 ring-1 ring-slate-200'
          }`}
        >
          <div className="flex flex-wrap items-center gap-2">
            <span className="font-medium">Margin @ full utilization</span>
            <Badge tone={marginImpact.after.grossMarginFraction >= 0.55 ? 'success' : 'warn'}>
              {formatPercent(marginImpact.after.grossMarginFraction)}
            </Badge>
            {Math.abs(marginImpact.marginDeltaFraction) >= 0.001 ? (
              <span>
                ({marginImpact.marginDeltaFraction >= 0 ? '+' : ''}
                {formatPercent(marginImpact.marginDeltaFraction)} vs current)
              </span>
            ) : null}
          </div>
          <p className="mt-1">
            COGS {formatUsd(marginImpact.before.cogsUsd)} → {formatUsd(marginImpact.after.cogsUsd)}
            {marginImpact.after.grossMarginFraction < 0.55 ? (
              <span className="ml-1 font-medium">
                — below 55% target; consider raising price or reducing included usage.
              </span>
            ) : null}
          </p>
        </div>
      ) : null}

      <div className="grid gap-4 sm:grid-cols-2">
        <FormField label="Speechmatics region" hint="Token mint region for live + batch STT.">
          <Select value={draft.region} onChange={(e) => set({ region: e.target.value })}>
            {REGIONS.map((r) => (
              <option key={r} value={r}>
                {r}
              </option>
            ))}
          </Select>
        </FormField>
        <div className="flex items-end pb-1">
          <Checkbox
            label="Lock region for subscribers"
            checked={draft.regionLocked}
            onChange={(regionLocked) => set({ regionLocked })}
          />
        </div>

        <FormField label="Live STT accuracy">
          <Select
            value={draft.liveAccuracy}
            onChange={(e) => set({ liveAccuracy: e.target.value })}
          >
            <option value="standard">Standard</option>
            <option value="enhanced">Enhanced</option>
          </Select>
        </FormField>
        <div className="flex items-end pb-1">
          <Checkbox
            label="Lock live accuracy"
            checked={draft.liveAccuracyLocked}
            onChange={(liveAccuracyLocked) => set({ liveAccuracyLocked })}
          />
        </div>

        <FormField label="Batch STT accuracy">
          <Select
            value={draft.batchAccuracy}
            onChange={(e) => set({ batchAccuracy: e.target.value })}
          >
            <option value="standard">Standard</option>
            <option value="enhanced">Enhanced</option>
          </Select>
        </FormField>
        <div className="flex items-end pb-1">
          <Checkbox
            label="Lock batch accuracy"
            checked={draft.batchAccuracyLocked}
            onChange={(batchAccuracyLocked) => set({ batchAccuracyLocked })}
          />
        </div>

        <FormField label="Live transcript mode">
          <Select
            value={draft.transcriptLatency}
            onChange={(e) => set({ transcriptLatency: e.target.value })}
          >
            <option value="speed">Speed</option>
            <option value="balanced">Balanced</option>
            <option value="accuracy">Accuracy</option>
          </Select>
        </FormField>
        <div className="flex items-end pb-1">
          <Checkbox
            label="Lock transcript mode"
            checked={draft.transcriptLatencyLocked}
            onChange={(transcriptLatencyLocked) => set({ transcriptLatencyLocked })}
          />
        </div>

        <ModelSelectField
          label="Recap model"
          hint="AssemblyAI LLM gateway model id."
          value={draft.recapModel}
          rateCards={rateCards}
          onChange={(recapModel) => set({ recapModel })}
        />

        <ModelSelectField
          label="Chat model"
          value={draft.chatModel}
          rateCards={rateCards}
          onChange={(chatModel) => set({ chatModel })}
        />

        <FormField label="Max speakers">
          <Input
            type="number"
            min={2}
            max={20}
            value={draft.maxSpeakers}
            onChange={(e) => set({ maxSpeakers: e.target.value })}
          />
        </FormField>

        <FormField label="Speaker threshold">
          <Input
            type="number"
            min={0.6}
            max={0.95}
            step={0.01}
            value={draft.speakerThreshold}
            onChange={(e) => set({ speakerThreshold: e.target.value })}
          />
        </FormField>

        <FormField
          label="Acoustic match threshold (local speaker clustering)"
          hint="Cosine cutoff for merging turns into the same on-device voice (0.35–0.90). Lower = fewer speakers (more merging); higher = more speakers (more splitting). Distinct from the vendor speaker threshold."
        >
          <Input
            type="number"
            min={0.35}
            max={0.9}
            step={0.01}
            value={draft.acousticMatchThreshold}
            onChange={(e) => set({ acousticMatchThreshold: e.target.value })}
          />
        </FormField>

        <FormField
          label="Local speaker context advance (ms)"
          hint="Recommended: 4000 ms. A controlled 20-speaker A/B retained more readers at 4000 ms than at 2000 ms while preserving overlapping 8-second acoustic handoffs. Valid range: 2000–8000."
        >
          <Input
            type="number"
            min={2000}
            max={8000}
            step={500}
            value={draft.localContextAdvanceMs}
            onChange={(e) => set({ localContextAdvanceMs: e.target.value })}
          />
        </FormField>

        <FormField
          label="Speaker diarization"
          hint="Local uses the on-device acoustic engine. Speech provider uses the selected transcription service’s speaker labels. Both modes share saved voice profiles and confirmed names; changes apply to new recordings."
        >
          <Select
            aria-label="Speaker diarization"
            value={draft.speakerIdentitySource}
            onChange={(e) => set({ speakerIdentitySource: e.target.value })}
          >
            <option value="local">Local acoustic engine</option>
            <option value="vendor">Speech provider</option>
          </Select>
        </FormField>

        <FormField
          label="Soniox stable-caption endpoints"
          hint="Recommended: enabled. Semantic endpoints lower final-caption delay; local acoustic identity remains vendor-independent."
        >
          <Checkbox
            label="Enable bounded endpoint detection"
            checked={draft.sonioxEndpointingEnabled}
            onChange={(sonioxEndpointingEnabled) => set({ sonioxEndpointingEnabled })}
          />
        </FormField>

        <FormField
          label="Soniox endpoint latency adjustment"
          hint="0–3. Recommended: 2. Higher values finalize sooner and may create more short endpoint rows."
        >
          <Input
            type="number"
            min={0}
            max={3}
            step={1}
            value={draft.sonioxEndpointLatencyAdjustmentLevel}
            onChange={(e) => set({ sonioxEndpointLatencyAdjustmentLevel: e.target.value })}
          />
        </FormField>

        <FormField
          label="Soniox endpoint sensitivity"
          hint="-1.0 to 1.0. Recommended: 0.3 for responsive semantic boundaries."
        >
          <Input
            type="number"
            min={-1}
            max={1}
            step={0.1}
            value={draft.sonioxEndpointSensitivity}
            onChange={(e) => set({ sonioxEndpointSensitivity: e.target.value })}
          />
        </FormField>

        <FormField
          label="Soniox maximum endpoint delay (ms)"
          hint="500–3000 ms. Recommended: 1500 ms. Applies to newly started Soniox sessions."
        >
          <Input
            type="number"
            min={500}
            max={3000}
            step={100}
            value={draft.sonioxEndpointMaxDelayMs}
            onChange={(e) => set({ sonioxEndpointMaxDelayMs: e.target.value })}
          />
        </FormField>

        <div className="sm:col-span-2">
          <Checkbox
            label="Post-meeting batch STT (adds batch COGS when enabled)"
            checked={draft.postMeetingBatchEnabled}
            onChange={(postMeetingBatchEnabled) => set({ postMeetingBatchEnabled })}
          />
        </div>
      </div>
    </div>
  );
}
