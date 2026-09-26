import type {
  AccuracyMode,
  PlanRevision,
  ProviderRateCard,
  SpeechmaticsRegion,
  TranscriptLatencyMode,
  UserConfigOverrideRequest,
} from '@lumen/shared-contracts';
import { useEffect, useState } from 'react';
import {
  bulkSetUserConfigOverride,
  clearUserConfigOverride,
  fetchUserConfigOverride,
  setUserConfigOverride,
} from '../../lib/admin-api.js';
import { speakerIdentitySourcePatch } from '../../lib/speaker-identity-patch.js';
import { ModelSelectField } from '../config/ModelSelectField.js';
import { AdminGuideCallout } from '../ui/AdminGuide.js';
import { Button } from '../ui/Button.js';
import { Checkbox, FormField, Input, Select } from '../ui/FormField.js';
import { Modal } from '../ui/Modal.js';

const ACCURACY = ['standard', 'enhanced'] as const;
const LATENCY = ['speed', 'balanced', 'accuracy'] as const;
const REGIONS = ['eu1', 'eu2', 'us1', 'us2', 'uk', 'au1'] as const;

type Draft = {
  liveAccuracy: string;
  batchAccuracy: string;
  transcriptLatency: string;
  region: string;
  recapModel: string;
  chatModel: string;
  maxSpeakers: string;
  speakerThreshold: string;
  acousticMatchThreshold: string;
  speakerIdentitySource: string;
  postMeetingBatchEnabled: boolean;
};

const emptyDraft = (): Draft => ({
  liveAccuracy: '',
  batchAccuracy: '',
  transcriptLatency: '',
  region: '',
  recapModel: '',
  chatModel: '',
  maxSpeakers: '',
  speakerThreshold: '',
  acousticMatchThreshold: '',
  speakerIdentitySource: '',
  postMeetingBatchEnabled: false,
});

function draftToOverride(
  draft: Draft,
  previousSource?: 'local' | 'vendor' | null
): UserConfigOverrideRequest {
  const out: UserConfigOverrideRequest = {};
  if (draft.liveAccuracy) out.liveAccuracy = draft.liveAccuracy as AccuracyMode;
  if (draft.batchAccuracy) out.batchAccuracy = draft.batchAccuracy as AccuracyMode;
  if (draft.transcriptLatency)
    out.transcriptLatency = draft.transcriptLatency as TranscriptLatencyMode;
  if (draft.region) out.region = draft.region as SpeechmaticsRegion;
  if (draft.recapModel.trim()) out.recapModel = draft.recapModel.trim();
  if (draft.chatModel.trim()) out.chatModel = draft.chatModel.trim();
  if (draft.maxSpeakers.trim()) out.maxSpeakers = Number(draft.maxSpeakers);
  if (draft.speakerThreshold.trim()) out.speakerThreshold = Number(draft.speakerThreshold);
  if (draft.acousticMatchThreshold.trim())
    out.acousticMatchThreshold = Number(draft.acousticMatchThreshold);
  Object.assign(out, speakerIdentitySourcePatch(draft.speakerIdentitySource, previousSource));
  if (draft.postMeetingBatchEnabled) out.postMeetingBatchEnabled = true;
  return out;
}

function ConfigFields({
  draft,
  onChange,
  rateCards,
  bulk = false,
}: {
  draft: Draft;
  onChange: (next: Draft) => void;
  rateCards: readonly ProviderRateCard[];
  bulk?: boolean;
}) {
  const set = (partial: Partial<Draft>) => onChange({ ...draft, ...partial });
  return (
    <div className="grid gap-4 sm:grid-cols-2">
      <FormField label="Live STT accuracy" hint="Leave blank to keep plan default.">
        <Select value={draft.liveAccuracy} onChange={(e) => set({ liveAccuracy: e.target.value })}>
          <option value="">— unchanged —</option>
          {ACCURACY.map((v) => (
            <option key={v} value={v}>
              {v}
            </option>
          ))}
        </Select>
      </FormField>
      <FormField label="Batch STT accuracy">
        <Select
          value={draft.batchAccuracy}
          onChange={(e) => set({ batchAccuracy: e.target.value })}
        >
          <option value="">— unchanged —</option>
          {ACCURACY.map((v) => (
            <option key={v} value={v}>
              {v}
            </option>
          ))}
        </Select>
      </FormField>
      <FormField label="Transcript mode">
        <Select
          value={draft.transcriptLatency}
          onChange={(e) => set({ transcriptLatency: e.target.value })}
        >
          <option value="">— unchanged —</option>
          {LATENCY.map((v) => (
            <option key={v} value={v}>
              {v}
            </option>
          ))}
        </Select>
      </FormField>
      <FormField label="Region">
        <Select value={draft.region} onChange={(e) => set({ region: e.target.value })}>
          <option value="">— unchanged —</option>
          {REGIONS.map((v) => (
            <option key={v} value={v}>
              {v}
            </option>
          ))}
        </Select>
      </FormField>
      <ModelSelectField
        label="Recap model"
        value={draft.recapModel}
        rateCards={rateCards}
        showEmptyOption
        onChange={(recapModel) => set({ recapModel })}
      />
      <ModelSelectField
        label="Chat model"
        value={draft.chatModel}
        rateCards={rateCards}
        showEmptyOption
        onChange={(chatModel) => set({ chatModel })}
      />
      <FormField
        label="Max speakers"
        hint="Diarization cap (2–20). Leave blank to inherit plan/global."
      >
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
        label="Speaker diarization"
        hint={`Choose local or speech-provider speaker separation for new recordings. Both modes share saved voice profiles and confirmed names. ${bulk ? 'Leave blank to keep the existing mode when merging, or inherit when replacing overrides.' : 'Leave blank to inherit the effective default.'}`}
      >
        <Select
          aria-label="Speaker diarization"
          value={draft.speakerIdentitySource}
          onChange={(e) => set({ speakerIdentitySource: e.target.value })}
        >
          <option value="">
            {bulk ? '— unchanged / inherit when replacing —' : '— inherit default —'}
          </option>
          <option value="vendor">Speech provider</option>
          <option value="local">Local acoustic engine (vendor-independent)</option>
        </Select>
      </FormField>
      <div className="sm:col-span-2">
        <Checkbox
          label="Enable post-meeting batch STT"
          checked={draft.postMeetingBatchEnabled}
          onChange={(postMeetingBatchEnabled) => set({ postMeetingBatchEnabled })}
        />
      </div>
    </div>
  );
}

export function UserConfigOverrideModal({
  open,
  userId,
  email,
  rateCards,
  onClose,
  onSaved,
}: {
  open: boolean;
  userId: string | null;
  email?: string | null;
  rateCards: readonly ProviderRateCard[];
  onClose: () => void;
  onSaved: () => void;
}) {
  const [draft, setDraft] = useState(emptyDraft());
  const [previousSource, setPreviousSource] = useState<'local' | 'vendor' | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open || !userId) return;
    setDraft(emptyDraft());
    setPreviousSource(null);
    setError(null);
    void fetchUserConfigOverride(userId)
      .then(({ override }) => {
        if (!override) return;
        setPreviousSource(override.speakerIdentitySource ?? null);
        setDraft({
          liveAccuracy: override.liveAccuracy ?? '',
          batchAccuracy: override.batchAccuracy ?? '',
          transcriptLatency: override.transcriptLatency ?? '',
          region: override.region ?? '',
          recapModel: override.recapModel ?? '',
          chatModel: override.chatModel ?? '',
          maxSpeakers: override.maxSpeakers !== undefined ? String(override.maxSpeakers) : '',
          speakerThreshold:
            override.speakerThreshold !== undefined ? String(override.speakerThreshold) : '',
          acousticMatchThreshold:
            override.acousticMatchThreshold !== undefined
              ? String(override.acousticMatchThreshold)
              : '',
          speakerIdentitySource: override.speakerIdentitySource ?? '',
          postMeetingBatchEnabled: override.postMeetingBatchEnabled ?? false,
        });
      })
      .catch((e) => setError(e instanceof Error ? e.message : String(e)));
  }, [open, userId]);

  const save = async () => {
    if (!userId) return;
    setBusy(true);
    setError(null);
    try {
      const override = draftToOverride(draft, previousSource);
      if (Object.keys(override).length === 0) {
        setError('Set at least one field to override.');
        return;
      }
      await setUserConfigOverride(userId, override);
      onSaved();
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const clear = async () => {
    if (!userId) return;
    setBusy(true);
    setError(null);
    try {
      await clearUserConfigOverride(userId);
      onSaved();
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      open={open}
      wide
      title="Managed config override"
      {...(userId
        ? {
            description: `Per-user settings for ${email ?? userId}. Merged on top of plan + global defaults.`,
          }
        : {})}
      onClose={onClose}
      footer={
        <>
          <Button variant="danger" onClick={() => void clear()} disabled={busy || !userId}>
            Clear override
          </Button>
          <Button variant="secondary" onClick={onClose} disabled={busy}>
            Cancel
          </Button>
          <Button onClick={() => void save()} disabled={busy || !userId}>
            {busy ? 'Saving…' : 'Save override'}
          </Button>
        </>
      }
    >
      <ConfigFields draft={draft} onChange={setDraft} rateCards={rateCards} />
      {error ? <p className="mt-4 text-sm text-rose-600">{error}</p> : null}
    </Modal>
  );
}

export function BulkUserConfigModal({
  open,
  plans,
  rateCards,
  initialUserIds,
  onClose,
  onSaved,
}: {
  open: boolean;
  plans: PlanRevision[];
  rateCards: readonly ProviderRateCard[];
  initialUserIds?: string[];
  onClose: () => void;
  onSaved: () => void;
}) {
  const [mode, setMode] = useState<'revision' | 'slug' | 'users'>('revision');
  const [planRevisionId, setPlanRevisionId] = useState('');
  const [planSlug, setPlanSlug] = useState('');
  const [userIdsRaw, setUserIdsRaw] = useState('');
  const [replace, setReplace] = useState(false);
  const [draft, setDraft] = useState(emptyDraft());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setDraft(emptyDraft());
    setError(null);
    setResult(null);
    if (initialUserIds?.length) {
      setMode('users');
      setUserIdsRaw(initialUserIds.join('\n'));
    } else {
      setMode('revision');
      setUserIdsRaw('');
    }
  }, [open, initialUserIds]);

  const submit = async () => {
    setBusy(true);
    setError(null);
    setResult(null);
    try {
      const override = draftToOverride(draft);
      if (Object.keys(override).length === 0) {
        setError('Set at least one field to apply.');
        return;
      }
      const userIds =
        mode === 'users'
          ? userIdsRaw
              .split(/[\s,]+/)
              .map((s) => s.trim())
              .filter(Boolean)
          : undefined;
      const res = await bulkSetUserConfigOverride({
        override,
        ...(replace ? { replace: true } : {}),
        ...(mode === 'revision' && planRevisionId ? { planRevisionId } : {}),
        ...(mode === 'slug' && planSlug ? { planSlug } : {}),
        ...(mode === 'users' && userIds?.length ? { userIds } : {}),
      });
      setResult(`Updated ${res.updatedCount} user(s).`);
      onSaved();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const slugs = [...new Set(plans.map((p) => p.planSlug))].sort();

  return (
    <Modal
      open={open}
      wide
      title="Bulk config override"
      description="Apply per-user overrides to everyone in the target group immediately (no canary). Use Config rollouts for staged promotion."
      onClose={onClose}
      footer={
        <>
          <Button variant="secondary" onClick={onClose} disabled={busy}>
            {result ? 'Close' : 'Cancel'}
          </Button>
          <Button onClick={() => void submit()} disabled={busy}>
            {busy ? 'Applying…' : 'Apply to users'}
          </Button>
        </>
      }
    >
      <div className="mb-4">
        <AdminGuideCallout guideId="bulk-config" />
      </div>
      <div className="mb-4 flex flex-wrap gap-2">
        {(['revision', 'slug', 'users'] as const).map((m) => (
          <Button key={m} variant={mode === m ? 'primary' : 'secondary'} onClick={() => setMode(m)}>
            {m === 'revision' ? 'By revision' : m === 'slug' ? 'By plan slug' : 'By user IDs'}
          </Button>
        ))}
      </div>

      {mode === 'revision' ? (
        <FormField
          label="Plan revision"
          hint="Target group = all users with a subscription on this revision."
          className="mb-4"
        >
          <Select value={planRevisionId} onChange={(e) => setPlanRevisionId(e.target.value)}>
            <option value="">Select revision…</option>
            {plans.map((p) => (
              <option key={p.id} value={p.id}>
                {p.displayName} · {p.id}
              </option>
            ))}
          </Select>
        </FormField>
      ) : null}

      {mode === 'slug' ? (
        <FormField
          label="Plan slug"
          hint="Target group = all users on any revision of this slug (e.g. every Pro subscriber)."
          className="mb-4"
        >
          <Select value={planSlug} onChange={(e) => setPlanSlug(e.target.value)}>
            <option value="">Select slug…</option>
            {slugs.map((s) => (
              <option key={s} value={s}>
                {s}
              </option>
            ))}
          </Select>
        </FormField>
      ) : null}

      {mode === 'users' ? (
        <FormField label="User IDs" hint="Comma or newline separated (max 500)." className="mb-4">
          <textarea
            className="w-full rounded-lg border border-slate-200 px-3 py-2 font-mono text-xs"
            rows={4}
            value={userIdsRaw}
            onChange={(e) => setUserIdsRaw(e.target.value)}
          />
        </FormField>
      ) : null}

      <Checkbox
        label="Replace existing overrides (instead of merge)"
        checked={replace}
        onChange={setReplace}
      />

      <div className="mt-6 border-t border-slate-200 pt-4">
        <ConfigFields draft={draft} onChange={setDraft} rateCards={rateCards} bulk />
      </div>

      {error ? <p className="mt-4 text-sm text-rose-600">{error}</p> : null}
      {result ? <p className="mt-4 text-sm text-emerald-700">{result}</p> : null}
    </Modal>
  );
}
