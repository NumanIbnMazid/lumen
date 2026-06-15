import { useState } from 'react';
import { Button } from '../components/ui/Button.js';
import { Card } from '../components/ui/Card.js';
import { ConfirmDialog } from '../components/ui/ConfirmDialog.js';
import { FormField, Input } from '../components/ui/FormField.js';
import { PageHeader } from '../components/ui/PageHeader.js';
import { Spinner } from '../components/ui/Spinner.js';
import { useAdminData } from '../hooks/useAdminData.js';
import { resetGlobalConfig, updateGlobalConfig } from '../lib/admin-api.js';

const FIELDS = [
  {
    key: 'recapModel' as const,
    label: 'Recap model',
    hint: 'Default LLM for meeting recaps across managed plans.',
    placeholder: 'e.g. gpt-4o-mini',
  },
  {
    key: 'chatModel' as const,
    label: 'Chat model',
    hint: 'Default model for in-session AI assistant.',
    placeholder: 'e.g. gpt-4o-mini',
  },
  {
    key: 'maxSpeakers' as const,
    label: 'Max speakers',
    hint: 'Upper bound on diarization labels (2–20).',
    placeholder: '8',
    type: 'number',
  },
  {
    key: 'speakerThreshold' as const,
    label: 'Speaker threshold',
    hint: 'Confidence cutoff for auto speaker assignment (0.6–0.95).',
    placeholder: '0.85',
    type: 'number',
  },
];

export function ConfigPage() {
  const { data, loading, reload } = useAdminData();
  const [draft, setDraft] = useState<Record<string, string>>({});
  const [saving, setSaving] = useState(false);
  const [confirmReset, setConfirmReset] = useState(false);
  const [message, setMessage] = useState<{ tone: 'ok' | 'err'; text: string } | null>(null);

  if (loading && !data) return <Spinner label="Loading config…" />;
  if (!data) return null;

  const cfg = data.config;
  const val = (key: keyof typeof cfg) =>
    draft[key] ?? (cfg[key] !== undefined ? String(cfg[key]) : '');

  const save = async () => {
    setSaving(true);
    setMessage(null);
    try {
      await updateGlobalConfig({
        ...(val('recapModel') ? { recapModel: val('recapModel') } : {}),
        ...(val('chatModel') ? { chatModel: val('chatModel') } : {}),
        ...(val('maxSpeakers') ? { maxSpeakers: Number(val('maxSpeakers')) } : {}),
        ...(val('speakerThreshold') ? { speakerThreshold: Number(val('speakerThreshold')) } : {}),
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
      setMessage({ tone: 'ok', text: 'Global defaults cleared.' });
    } catch (e) {
      setMessage({
        tone: 'err',
        text: e instanceof Error ? e.message : String(e),
      });
    } finally {
      setSaving(false);
    }
  };

  return (
    <>
      <PageHeader
        title="Managed config"
        description="Org-wide defaults layered under each plan’s technical profile."
        action={
          <div className="flex flex-wrap gap-2">
            <Button variant="secondary" onClick={() => setConfirmReset(true)} disabled={saving}>
              Reset all
            </Button>
            <Button onClick={save} disabled={saving}>
              {saving ? 'Saving…' : 'Save changes'}
            </Button>
          </div>
        }
      />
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
        description="Leave a field empty on save to keep the current stored value unchanged."
      >
        <div className="grid gap-6 sm:grid-cols-2">
          {FIELDS.map((field) => (
            <FormField key={field.key} label={field.label} hint={field.hint}>
              <Input
                type={field.type ?? 'text'}
                placeholder={field.placeholder}
                value={val(field.key)}
                onChange={(e) => setDraft((d) => ({ ...d, [field.key]: e.target.value }))}
              />
            </FormField>
          ))}
        </div>
      </Card>

      <ConfirmDialog
        open={confirmReset}
        title="Reset global config?"
        description="Clears all org-wide defaults. Plan technical profiles are unaffected."
        confirmLabel="Reset all"
        busy={saving}
        onCancel={() => setConfirmReset(false)}
        onConfirm={() => void reset()}
      />
    </>
  );
}
