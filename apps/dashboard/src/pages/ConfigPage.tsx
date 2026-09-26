import { useMemo, useState } from 'react';
import { Link } from 'react-router-dom';
import { RetentionStatusCard } from '../components/RetentionStatusCard.js';
import { ModelSelectField } from '../components/config/ModelSelectField.js';
import { AdminGuidePanel, AdminHelpButton } from '../components/ui/AdminGuide.js';
import { Button } from '../components/ui/Button.js';
import { Card } from '../components/ui/Card.js';
import { ConfirmDialog } from '../components/ui/ConfirmDialog.js';
import { Checkbox, FormField, Input, Select } from '../components/ui/FormField.js';
import { PageHeader } from '../components/ui/PageHeader.js';
import { Spinner } from '../components/ui/Spinner.js';
import { useAdminData } from '../hooks/useAdminData.js';
import { resetGlobalConfig, updateGlobalConfig } from '../lib/admin-api.js';
import { speakerIdentitySourcePatch } from '../lib/speaker-identity-patch.js';

export function ConfigPage() {
  const { data, loading, reload } = useAdminData();
  const [draft, setDraft] = useState<Record<string, string | boolean>>({});
  const [saving, setSaving] = useState(false);
  const [confirmReset, setConfirmReset] = useState(false);
  const [message, setMessage] = useState<{ tone: 'ok' | 'err'; text: string } | null>(null);

  const rateCards = useMemo(() => data?.rateCards ?? [], [data?.rateCards]);

  if (loading && !data) return <Spinner label="Loading config…" />;
  if (!data) return null;

  const cfg = data.config;
  const val = (key: keyof typeof cfg): string => {
    const raw = draft[key];
    if (typeof raw === 'string') return raw;
    if (raw !== undefined) return String(raw);
    return cfg[key] !== undefined ? String(cfg[key]) : '';
  };
  const boolVal = (key: keyof typeof cfg, fallback = false) =>
    typeof draft[key] === 'boolean' ? draft[key] : Boolean(cfg[key] ?? fallback);
  const endpointVal = (
    key: 'latencyAdjustmentLevel' | 'sensitivity' | 'maxDelayMs',
    fallback: number
  ): string => {
    const draftKey = `sonioxEndpointing.${key}`;
    const raw = draft[draftKey];
    if (typeof raw === 'string') return raw;
    return String(cfg.sonioxEndpointing?.[key] ?? fallback);
  };
  const endpointEnabled =
    typeof draft.sonioxEndpointingEnabled === 'boolean'
      ? draft.sonioxEndpointingEnabled
      : (cfg.sonioxEndpointing?.enabled ?? true);

  const save = async () => {
    setSaving(true);
    setMessage(null);
    try {
      await updateGlobalConfig({
        ...(val('recapModel') ? { recapModel: val('recapModel') } : {}),
        ...(val('chatModel') ? { chatModel: val('chatModel') } : {}),
        ...(val('maxSpeakers') ? { maxSpeakers: Number(val('maxSpeakers')) } : {}),
        ...(val('speakerThreshold') ? { speakerThreshold: Number(val('speakerThreshold')) } : {}),
        ...(val('acousticMatchThreshold')
          ? { acousticMatchThreshold: Number(val('acousticMatchThreshold')) }
          : {}),
        ...(val('localContextAdvanceMs')
          ? { localContextAdvanceMs: Number(val('localContextAdvanceMs')) }
          : {}),
        ...speakerIdentitySourcePatch(val('speakerIdentitySource'), cfg.speakerIdentitySource),
        sonioxEndpointing: {
          enabled: endpointEnabled,
          latencyAdjustmentLevel: Number(endpointVal('latencyAdjustmentLevel', 2)),
          sensitivity: Number(endpointVal('sensitivity', 0.3)),
          maxDelayMs: Number(endpointVal('maxDelayMs', 1500)),
        },
        postMeetingBatchEnabled: boolVal('postMeetingBatchEnabled', false),
      });
      await reload();
      setDraft({});
      setMessage({ tone: 'ok', text: 'Global defaults saved.' });
    } catch (e) {
      setMessage({
        tone: 'err',
        text: e instanceof Error ? e.message : String(e),
      });
    } finally {
      setSaving(false);
    }
  };

  const reset = async () => {
    setSaving(true);
    setMessage(null);
    try {
      await resetGlobalConfig();
      await reload();
      setDraft({});
      setConfirmReset(false);
      setMessage({
        tone: 'ok',
        text: 'Global overrides cleared; plan recommendations are active again.',
      });
    } catch (e) {
      setMessage({
        tone: 'err',
        text: e instanceof Error ? e.message : String(e),
      });
    } finally {
      setSaving(false);
    }
  };

  const recapModel =
    draft.recapModel !== undefined ? String(draft.recapModel) : (cfg.recapModel ?? '');
  const chatModel = draft.chatModel !== undefined ? String(draft.chatModel) : (cfg.chatModel ?? '');

  return (
    <>
      <PageHeader
        title="Managed config"
        description="Org-wide scalar defaults — layered with plan profiles and per-user overrides. Reset all clears these overrides and restores each plan's measured recommendations."
        action={
          <div className="flex flex-wrap gap-2">
            <AdminHelpButton guideId="managed-config" />
            <Button variant="secondary" onClick={() => setConfirmReset(true)} disabled={saving}>
              Use plan defaults
            </Button>
            <Button onClick={save} disabled={saving}>
              {saving ? 'Saving…' : 'Save changes'}
            </Button>
          </div>
        }
      />
      <AdminGuidePanel guideId="managed-config" />
      {message ? (
        <p
          className={`mb-4 rounded-lg border px-4 py-2 text-sm ${
            message.tone === 'ok'
              ? 'border-emerald-200 bg-emerald-50 text-emerald-800'
              : 'border-rose-200 bg-rose-50 text-rose-800'
          }`}
        >
          {message.text}
        </p>
      ) : null}
      <Card
        title="Global defaults"
        description="Scalars only. When set, global values override plan defaults unless a user has a per-user override."
      >
        <p className="mb-6 text-sm text-slate-500">
          Precedence: per-user override → global (this page) → plan revision. Policy fields
          (accuracy, region) are edited on Plans. LLM options come from{' '}
          <Link to="/rate-cards" className="text-indigo-700 underline">
            rate cards
          </Link>{' '}
          (AssemblyAI gateway SKUs).
        </p>
        <div className="grid gap-6 sm:grid-cols-2">
          <ModelSelectField
            label="Recap model"
            hint="Default LLM for meeting recaps across managed plans."
            value={recapModel}
            rateCards={rateCards}
            onChange={(recapModel) => setDraft((d) => ({ ...d, recapModel }))}
          />
          <ModelSelectField
            label="Chat model"
            hint="Default model for in-session AI assistant."
            value={chatModel}
            rateCards={rateCards}
            onChange={(chatModel) => setDraft((d) => ({ ...d, chatModel }))}
          />
          <FormField
            label="Max speakers"
            hint="Diarization ceiling (2–20), not a target. Recommended: 20, so real 15–20 person calls are not truncated; weak one-window hypotheses remain suppressed by the local engine."
          >
            <Input
              type="number"
              min={2}
              max={20}
              placeholder="20"
              value={val('maxSpeakers')}
              onChange={(e) => setDraft((d) => ({ ...d, maxSpeakers: e.target.value }))}
            />
          </FormField>
          <FormField
            label="Speaker threshold"
            hint="Confidence cutoff for auto speaker assignment (0.6–0.95)."
          >
            <Input
              type="number"
              min={0.6}
              max={0.95}
              step={0.01}
              placeholder="0.85"
              value={val('speakerThreshold')}
              onChange={(e) => setDraft((d) => ({ ...d, speakerThreshold: e.target.value }))}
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
              placeholder="0.55"
              value={val('acousticMatchThreshold')}
              onChange={(e) => setDraft((d) => ({ ...d, acousticMatchThreshold: e.target.value }))}
            />
          </FormField>
          <FormField
            label="Soniox stable-caption endpoints"
            hint="Recommended: on. Semantic endpoints make stable transcript rows arrive promptly; local acoustic identity remains independent of these vendor boundaries."
          >
            <Checkbox
              label="Enable bounded Soniox endpoint detection"
              checked={endpointEnabled}
              onChange={(sonioxEndpointingEnabled) =>
                setDraft((d) => ({ ...d, sonioxEndpointingEnabled }))
              }
            />
          </FormField>
          <FormField
            label="Soniox endpoint latency adjustment"
            hint="0–3. Recommended: 2. Higher values finalize sooner but can create more short endpoint rows."
          >
            <Input
              type="number"
              min={0}
              max={3}
              step={1}
              value={endpointVal('latencyAdjustmentLevel', 2)}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  'sonioxEndpointing.latencyAdjustmentLevel': e.target.value,
                }))
              }
            />
          </FormField>
          <FormField
            label="Soniox endpoint sensitivity"
            hint="-1.0 to 1.0. Recommended: 0.3, which favors responsive but still semantic turns."
          >
            <Input
              type="number"
              min={-1}
              max={1}
              step={0.1}
              value={endpointVal('sensitivity', 0.3)}
              onChange={(e) =>
                setDraft((d) => ({ ...d, 'sonioxEndpointing.sensitivity': e.target.value }))
              }
            />
          </FormField>
          <FormField
            label="Soniox maximum endpoint delay (ms)"
            hint="500–3000 ms. Recommended: 1500 ms. This bounds silence-to-final delay for new recordings."
          >
            <Input
              type="number"
              min={500}
              max={3000}
              step={100}
              value={endpointVal('maxDelayMs', 1500)}
              onChange={(e) =>
                setDraft((d) => ({ ...d, 'sonioxEndpointing.maxDelayMs': e.target.value }))
              }
            />
          </FormField>
          <FormField
            label="Local speaker context advance (ms)"
            hint="Recommended: 4000 ms. The local engine analyses overlapping 8-second windows; a controlled 20-speaker A/B retained more readers at 4000 ms than at 2000 ms, while preserving handoff overlap. Valid range: 2000–8000. Applies to new recordings."
          >
            <Input
              type="number"
              min={2000}
              max={8000}
              step={500}
              placeholder="4000"
              value={val('localContextAdvanceMs')}
              onChange={(e) => setDraft((d) => ({ ...d, localContextAdvanceMs: e.target.value }))}
            />
          </FormField>
          <FormField
            label="Speaker diarization"
            hint="Choose who separates speakers, independently of the transcription provider. Saved voice profiles and confirmed names are shared across both modes. Applies to new recordings."
          >
            <Select
              aria-label="Speaker diarization"
              value={val('speakerIdentitySource')}
              onChange={(e) => setDraft((d) => ({ ...d, speakerIdentitySource: e.target.value }))}
            >
              <option value="">— plan default —</option>
              <option value="local">Local acoustic engine</option>
              <option value="vendor">Speech provider</option>
            </Select>
          </FormField>
          <FormField
            label="Automatic post-meeting batch"
            hint="Default OFF. When enabled, desktop clients may run a server-side Speechmatics batch pass after a meeting. Keep off to avoid extra STT cost."
            className="sm:col-span-2"
          >
            <Checkbox
              label="Enable automatic batch transcription after meetings"
              checked={boolVal('postMeetingBatchEnabled', false)}
              onChange={(postMeetingBatchEnabled) =>
                setDraft((d) => ({ ...d, postMeetingBatchEnabled }))
              }
            />
          </FormField>
        </div>
      </Card>

      <div className="mt-6">
        <RetentionStatusCard />
      </div>

      <ConfirmDialog
        open={confirmReset}
        title="Use plan recommendations?"
        description="Clears all org-wide overrides, including speaker tuning. Each account immediately falls back to its plan technical profile; plan profiles are unaffected."
        confirmLabel="Use plan defaults"
        busy={saving}
        onCancel={() => setConfirmReset(false)}
        onConfirm={() => void reset()}
      />
    </>
  );
}
