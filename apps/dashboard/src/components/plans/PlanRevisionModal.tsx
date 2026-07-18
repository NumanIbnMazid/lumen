import type { PlanRevision, ProviderRateCard } from '@lumen/shared-contracts';
import { useEffect, useRef, useState } from 'react';
import { Button } from '../ui/Button.js';
import { Checkbox, FormField, Input, Select } from '../ui/FormField.js';
import { Modal } from '../ui/Modal.js';
import {
  type PlanTechnicalDraft,
  PlanTechnicalProfileEditor,
  technicalDraftFromPlan,
} from './PlanTechnicalProfileEditor.js';
import { planRevisionModalInitKey } from './planRevisionModalInit.js';

export type PlanRevisionDraft = {
  baseRevisionId: string;
  planSlug: string;
  displayName: string;
  priceUsd: string;
  includedMinutes: string;
  aiCredits: string;
  overageUsdPerHour: string;
  paddlePriceId: string;
  isPublic: boolean;
  technical: PlanTechnicalDraft;
};

function draftFromPlan(plan: PlanRevision): PlanRevisionDraft {
  return {
    baseRevisionId: plan.id,
    planSlug: plan.planSlug,
    displayName: plan.displayName,
    priceUsd: String(plan.priceUsd),
    includedMinutes: String(plan.includedMinutes),
    aiCredits: String(plan.aiCredits),
    overageUsdPerHour: String(plan.overageUsdPerHour),
    paddlePriceId: plan.paddlePriceId ?? '',
    isPublic: plan.isPublic,
    technical: technicalDraftFromPlan(plan),
  };
}

const emptyTechnicalDraft = (): PlanTechnicalDraft => ({
  region: 'eu1',
  regionLocked: true,
  liveAccuracy: 'standard',
  liveAccuracyLocked: true,
  batchAccuracy: 'standard',
  batchAccuracyLocked: false,
  transcriptLatency: 'balanced',
  transcriptLatencyLocked: false,
  recapModel: 'gpt-5-nano',
  chatModel: 'gemini-2.5-flash-lite',
  maxSpeakers: '20',
  speakerThreshold: '0.82',
  acousticMatchThreshold: '0.55',
  localContextAdvanceMs: '4000',
  speakerIdentitySource: 'local',
  sonioxEndpointingEnabled: true,
  sonioxEndpointLatencyAdjustmentLevel: '2',
  sonioxEndpointSensitivity: '0.3',
  sonioxEndpointMaxDelayMs: '1500',
  postMeetingBatchEnabled: false,
});

const emptyDraft = (): PlanRevisionDraft => ({
  baseRevisionId: '',
  planSlug: '',
  displayName: '',
  priceUsd: '',
  includedMinutes: '',
  aiCredits: '',
  overageUsdPerHour: '',
  paddlePriceId: '',
  isPublic: true,
  technical: emptyTechnicalDraft(),
});

export function PlanRevisionModal({
  open,
  mode,
  plans,
  editRevisionId,
  subscriberCount = 0,
  initialBaseId,
  suggestedPriceUsd,
  rateCards,
  busy,
  error,
  onClose,
  onSubmit,
}: {
  open: boolean;
  mode: 'create' | 'edit';
  plans: PlanRevision[];
  /** Revision id being edited — looked up fresh from `plans`. */
  editRevisionId?: string | null;
  subscriberCount?: number;
  initialBaseId?: string;
  suggestedPriceUsd?: number;
  rateCards: ProviderRateCard[];
  busy: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (draft: PlanRevisionDraft) => Promise<void>;
}) {
  const [draft, setDraft] = useState<PlanRevisionDraft>(emptyDraft);
  const lastInitKeyRef = useRef('');
  const pricingLocked = mode === 'edit' && subscriberCount > 0;
  const editRevision = editRevisionId ? plans.find((p) => p.id === editRevisionId) : undefined;
  const base = plans.find((p) => p.id === draft.baseRevisionId);

  const initKey = planRevisionModalInitKey({
    open,
    mode,
    editRevisionId,
    initialBaseId,
    suggestedPriceUsd,
  });

  // Initialize draft when the modal opens or fork target changes — not when admin
  // data auto-refreshes every 60s (that would wipe in-progress edits).
  useEffect(() => {
    if (!open) {
      lastInitKeyRef.current = '';
      return;
    }
    if (lastInitKeyRef.current === initKey) return;
    lastInitKeyRef.current = initKey;

    if (mode === 'edit' && editRevisionId) {
      const rev = plans.find((p) => p.id === editRevisionId);
      if (rev) setDraft(draftFromPlan(rev));
      return;
    }
    if (initialBaseId) {
      const forkBase = plans.find((p) => p.id === initialBaseId);
      const next = forkBase
        ? draftFromPlan(forkBase)
        : { ...emptyDraft(), baseRevisionId: initialBaseId };
      if (suggestedPriceUsd !== undefined) {
        next.priceUsd = String(suggestedPriceUsd);
      }
      next.paddlePriceId = '';
      setDraft(next);
    } else {
      setDraft(emptyDraft());
    }
  }, [open, initKey, plans, mode, editRevisionId, initialBaseId, suggestedPriceUsd]);

  const applyBase = (id: string) => {
    const plan = plans.find((p) => p.id === id);
    const next = plan ? draftFromPlan(plan) : { ...emptyDraft(), baseRevisionId: id };
    next.paddlePriceId = '';
    setDraft(next);
  };

  const technicalBasePlan =
    mode === 'edit' && editRevision ? editRevision : (base ?? editRevision ?? plans[0]);

  const submit = () => {
    if (mode === 'create' && !draft.baseRevisionId) return;
    if (mode === 'edit' && !editRevisionId) return;
    void onSubmit(draft);
  };

  return (
    <Modal
      open={open}
      wide
      title={mode === 'edit' ? 'Edit plan revision' : 'Create plan revision'}
      description={
        mode === 'edit'
          ? pricingLocked
            ? `${subscriberCount} paid subscriber(s) pinned to this revision — pricing fields are locked. You can still update the Paddle price id, display name, and visibility. Fork a new revision to change price or allowances.`
            : 'Update this revision in place. No paid subscribers are pinned yet, so pricing fields can still be changed.'
          : 'Fork an existing revision. Same product slug = new version (grandfathering). Change the slug only when launching a separate product line.'
      }
      onClose={onClose}
      footer={
        <>
          <Button variant="secondary" onClick={onClose} disabled={busy}>
            Cancel
          </Button>
          <Button
            onClick={submit}
            disabled={
              busy ||
              (mode === 'create' && !draft.baseRevisionId) ||
              (mode === 'edit' && !editRevisionId)
            }
          >
            {busy ? 'Saving…' : mode === 'edit' ? 'Save changes' : 'Create revision'}
          </Button>
        </>
      }
    >
      <div className="grid gap-4 sm:grid-cols-2">
        {mode === 'edit' && editRevision ? (
          <>
            <FormField label="Revision ID" className="sm:col-span-2">
              <Input value={editRevision.id} readOnly className="font-mono text-xs" />
            </FormField>
            <FormField label="Product slug" hint="Shared by all versions of this product.">
              <Input value={editRevision.planSlug} readOnly className="font-mono text-xs" />
            </FormField>
            <FormField label="Version">
              <Input value={`v${editRevision.version}`} readOnly />
            </FormField>
          </>
        ) : (
          <FormField
            label="Base revision"
            hint="Start from an existing plan and adjust only what changed."
            className="sm:col-span-2"
          >
            <Select value={draft.baseRevisionId} onChange={(e) => applyBase(e.target.value)}>
              <option value="">Choose a plan to fork…</option>
              {[...plans]
                .sort((a, b) =>
                  `${a.planSlug}:${a.version}`.localeCompare(`${b.planSlug}:${b.version}`)
                )
                .map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.displayName} · {p.planSlug} · v{p.version} · {p.id}
                  </option>
                ))}
            </Select>
          </FormField>
        )}

        {mode === 'create' && base ? (
          <p className="sm:col-span-2 rounded-lg bg-slate-50 px-3 py-2 text-xs text-slate-600">
            Forking <strong>{base.id}</strong> ({base.planSlug} v{base.version}). New revision will
            be <strong>{draft.planSlug || base.planSlug}</strong> v
            {Math.max(
              ...plans
                .filter((p) => p.planSlug === (draft.planSlug || base.planSlug))
                .map((p) => p.version),
              0
            ) + 1}
            .
          </p>
        ) : null}

        {mode === 'create' ? (
          <FormField
            label="Product slug"
            hint="Leave as-is for a new version of the same plan. Change only for a new product line."
            className="sm:col-span-2"
          >
            <Input
              value={draft.planSlug}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  planSlug: e.target.value.toLowerCase().replace(/[^a-z0-9-]/g, ''),
                }))
              }
              placeholder={base?.planSlug ?? 'starter'}
              className="font-mono text-xs"
            />
          </FormField>
        ) : null}

        <FormField label="Display name">
          <Input
            value={draft.displayName}
            onChange={(e) => setDraft((d) => ({ ...d, displayName: e.target.value }))}
            placeholder="Pro"
          />
        </FormField>

        <FormField
          label="Paddle price ID"
          hint="From Paddle → Catalog → Prices (e.g. pri_01…). Required for checkout."
          className="sm:col-span-2"
        >
          <Input
            value={draft.paddlePriceId}
            onChange={(e) => setDraft((d) => ({ ...d, paddlePriceId: e.target.value.trim() }))}
            placeholder="pri_01…"
            className="font-mono text-xs"
          />
        </FormField>

        <FormField label="Price (USD / month)" hint="Use 0 for free tiers.">
          <Input
            type="number"
            min={0}
            step={0.01}
            value={draft.priceUsd}
            disabled={pricingLocked}
            onChange={(e) => setDraft((d) => ({ ...d, priceUsd: e.target.value }))}
          />
        </FormField>

        <FormField label="Included minutes" hint="Transcription minutes per billing period.">
          <Input
            type="number"
            min={0}
            value={draft.includedMinutes}
            disabled={pricingLocked}
            onChange={(e) => setDraft((d) => ({ ...d, includedMinutes: e.target.value }))}
          />
        </FormField>

        <FormField label="AI credits" hint="Chat + recap budget per period.">
          <Input
            type="number"
            min={0}
            value={draft.aiCredits}
            disabled={pricingLocked}
            onChange={(e) => setDraft((d) => ({ ...d, aiCredits: e.target.value }))}
          />
        </FormField>

        <FormField label="Overage (USD / hour)" hint="0 disables metered overage.">
          <Input
            type="number"
            min={0}
            step={0.01}
            value={draft.overageUsdPerHour}
            disabled={pricingLocked}
            onChange={(e) => setDraft((d) => ({ ...d, overageUsdPerHour: e.target.value }))}
          />
        </FormField>

        <div className="sm:col-span-2">
          <Checkbox
            label="Show on public pricing page"
            checked={draft.isPublic}
            onChange={(isPublic) => setDraft((d) => ({ ...d, isPublic }))}
          />
        </div>
      </div>

      {technicalBasePlan ? (
        <PlanTechnicalProfileEditor
          draft={draft.technical}
          onChange={(technical) => setDraft((d) => ({ ...d, technical }))}
          rateCards={rateCards}
          basePlan={technicalBasePlan}
          pricingDraft={{
            priceUsd: draft.priceUsd,
            includedMinutes: draft.includedMinutes,
            aiCredits: draft.aiCredits,
          }}
        />
      ) : null}

      {error ? <p className="mt-4 text-sm text-rose-600">{error}</p> : null}
    </Modal>
  );
}
