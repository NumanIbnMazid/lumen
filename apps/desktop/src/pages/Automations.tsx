import type { ReactNode } from 'react';
import { TowlineConnection } from '../components/TowlineConnection.js';
import { PageHeader } from '../components/ui/index.js';
import { useSettings } from '../hooks/useSettings.js';
import { presentAppError } from '../lib/globalErrorHandlers.js';

/**
 * Automations surface (LUM-0034 phase C scaffold → phase F). The "set it and it
 * happens" home for capture rules, summary templates, and integration
 * destinations (design: desktop-ia-design.md §4).
 *
 * Phase F wires the first real **Rule** — post-meeting auto batch transcription,
 * backed by the existing `postMeetingBatchEnabled` setting — so the surface does
 * something real instead of only showing an empty state. Templates and
 * Integrations remain sign-posted as upcoming (their own tickets: LUM-0035 /
 * LUM-0045 / LUM-0046).
 */

/** Accessible on/off switch, token-themed so it inherits every theme. */
function Switch({
  checked,
  onChange,
  disabled,
  label,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  disabled?: boolean;
  label: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className="relative inline-flex h-6 w-11 shrink-0 items-center rounded-full transition-colors disabled:cursor-not-allowed disabled:opacity-50"
      style={{
        backgroundColor: checked ? 'var(--lumen-accent-from)' : 'var(--lumen-input-fill)',
        border: '1px solid var(--lumen-glass-border)',
      }}
    >
      <span
        className="inline-block h-4 w-4 rounded-full bg-white transition-transform"
        style={{ transform: checked ? 'translateX(22px)' : 'translateX(3px)' }}
      />
    </button>
  );
}

function SectionHeading({ title, subtitle }: { title: string; subtitle: string }) {
  return (
    <div>
      <h2 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
        {title}
      </h2>
      <p className="mt-0.5 text-xs" style={{ color: 'var(--lumen-text-tertiary)' }}>
        {subtitle}
      </p>
    </div>
  );
}

function ComingSoonCard({ title, description }: { title: string; description: string }) {
  return (
    <div
      className="flex items-center justify-between gap-4 rounded-xl border border-dashed px-4 py-3"
      style={{ borderColor: 'var(--lumen-glass-border)' }}
    >
      <div>
        <p className="text-sm font-medium" style={{ color: 'var(--lumen-text-secondary)' }}>
          {title}
        </p>
        <p className="mt-0.5 text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
          {description}
        </p>
      </div>
      <span
        className="shrink-0 rounded-full px-2 py-0.5 text-[10px] font-medium"
        style={{
          color: 'var(--lumen-text-tertiary)',
          backgroundColor: 'var(--lumen-input-fill)',
          border: '1px solid var(--lumen-glass-border)',
        }}
      >
        Coming soon
      </span>
    </div>
  );
}

/**
 * Pure presentational surface — no hooks, no Tauri — so it renders in tests
 * without a `SettingsProvider`. The page wrapper feeds it live settings.
 */
export function AutomationsView({
  autoTranscribeEnabled,
  onToggleAutoTranscribe,
  saving,
  integration,
}: {
  autoTranscribeEnabled: boolean;
  onToggleAutoTranscribe: (next: boolean) => void;
  saving: boolean;
  integration?: ReactNode;
}) {
  return (
    <div className="mx-auto flex min-h-full w-full max-w-3xl flex-col px-6 py-8">
      <header className="mb-6">
        <PageHeader
          title="Automations"
          subtitle="Capture rules, summary templates, and integrations — set them once and let Lumen do the rest."
        />
      </header>

      {/* Rules */}
      <section className="space-y-3">
        <SectionHeading
          title="Rules"
          subtitle="Actions Lumen runs automatically around your meetings."
        />
        <div className="glass rounded-2xl p-4">
          <div className="flex items-start justify-between gap-4">
            <div className="min-w-0">
              <p className="text-sm font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
                Auto-transcribe after a meeting
              </p>
              <p className="mt-1 text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
                Run a post-meeting batch transcription automatically when live captions did not
                produce a transcript.
              </p>
              <p className="mt-2 text-[11px]" style={{ color: 'var(--lumen-text-muted)' }}>
                Off by default — batch transcription can incur Speechmatics cost. You can always
                re-transcribe a session manually instead.
              </p>
            </div>
            <div className="flex shrink-0 flex-col items-end gap-1">
              <Switch
                checked={autoTranscribeEnabled}
                onChange={onToggleAutoTranscribe}
                disabled={saving}
                label="Auto-transcribe after a meeting"
              />
              <span className="text-[10px]" style={{ color: 'var(--lumen-text-tertiary)' }}>
                {autoTranscribeEnabled ? 'On' : 'Off'}
              </span>
            </div>
          </div>
        </div>
      </section>

      {/* Templates */}
      <section className="mt-6 space-y-3">
        <SectionHeading
          title="Summary templates"
          subtitle="Reusable recap structures applied to new meetings."
        />
        <ComingSoonCard
          title="Custom recap templates"
          description="Define sections and instructions once, then pick them per meeting."
        />
      </section>

      {/* Integrations */}
      <section className="mt-6 space-y-3">
        <SectionHeading
          title="Integrations"
          subtitle="Send recaps and highlights to the tools you already use."
        />
        {integration}
        <ComingSoonCard
          title="Export & webhook destinations"
          description="Auto-deliver recaps to your calendar, docs, or CRM after each meeting."
        />
      </section>
    </div>
  );
}

export function AutomationsPage() {
  const { settings, saving, save } = useSettings();
  const autoTranscribeEnabled = settings?.postMeetingBatchEnabled ?? false;
  return (
    <AutomationsView
      autoTranscribeEnabled={autoTranscribeEnabled}
      saving={saving}
      integration={<TowlineConnection />}
      onToggleAutoTranscribe={(next) => {
        if (!settings) return;
        void save({ ...settings, postMeetingBatchEnabled: next }).catch((error) =>
          presentAppError(error, { command: 'save_settings' })
        );
      }}
    />
  );
}
