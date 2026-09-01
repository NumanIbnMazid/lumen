import { useCallback, useEffect, useState } from 'react';
import { useRecordingStable } from '../hooks/useRecording.js';
import { type Settings, useSettings } from '../hooks/useSettings.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';
import { isTemplateValid } from '../lib/summaryTemplateCatalog.js';
import {
  TRANSCRIPTION_LANGUAGE_AUTO_HINT,
  TRANSCRIPTION_LANGUAGE_OPTIONS,
} from '../lib/transcriptionLanguageOptions.js';
import { RecapTemplatePicker } from './RecapTemplatePicker.js';
import { SummaryTemplateManagerModal } from './SummaryTemplateManagerModal.js';
import { SYSTEM_AUDIO_PREFLIGHT_HEADLINE, SystemAudioNotice } from './SystemAudioNotice.js';
import { VendorIndicator } from './VendorIndicator.js';

interface AudioDeviceRow {
  name: string;
  isDefault: boolean;
}

/**
 * Sidebar recap-defaults collapsible state. Persisted in localStorage so
 * the user's preference for showing or hiding the recap defaults panel
 * survives reloads. Default is **collapsed** — the panel is a power-user
 * affordance and most users won't touch it during a recording.
 */
const RECAP_PANEL_STORAGE_KEY = 'lumen.sidebar.recapDefaultsExpanded';

const INCOMPLETE_CUSTOM_RECAP_TEMPLATE_MSG =
  'That custom template is incomplete. Open “View all templates”, finish title, session context, and sections, then pick it again.';

function readRecapPanelPref(): boolean {
  try {
    return globalThis.localStorage?.getItem(RECAP_PANEL_STORAGE_KEY) === 'true';
  } catch {
    return false;
  }
}

function writeRecapPanelPref(expanded: boolean): void {
  try {
    globalThis.localStorage?.setItem(RECAP_PANEL_STORAGE_KEY, expanded ? 'true' : 'false');
  } catch {
    // localStorage may be unavailable (private mode, sandbox) — current
    // session behaviour is unaffected; we just don't persist.
  }
}

/**
 * ISO language codes the recap LLM is allowed to render output in.
 * Mirrors the catalogue used by the Settings page's "Recap prose
 * language" field so the two surfaces stay in lockstep.
 */
const RECAP_LANGUAGE_OPTIONS: { value: string; label: string }[] = [
  { value: 'en', label: 'English' },
  { value: 'es', label: 'Español' },
  { value: 'fr', label: 'Français' },
  { value: 'de', label: 'Deutsch' },
  { value: 'bn', label: 'বাংলা' },
  { value: 'hi', label: 'हिन्दी' },
  { value: 'ja', label: '日本語' },
  { value: 'zh', label: '中文' },
  { value: 'pt', label: 'Português' },
  { value: 'ar', label: 'العربية' },
  { value: 'ru', label: 'Русский' },
];

/**
 * Mic, language, and system audio capture — persisted settings (sidebar only).
 * Mic and language are locked while recording; system audio can still be toggled mid-session.
 */
export function RecordingInputControls({ className = '' }: { className?: string }) {
  const { settings, save, saving } = useSettings();
  const { status } = useRecordingStable();
  const [devices, setDevices] = useState<AudioDeviceRow[]>([]);
  // Collapsible recap-defaults panel — hidden by default; survives
  // reloads via localStorage.
  const [recapExpanded, setRecapExpanded] = useState<boolean>(() => readRecapPanelPref());
  useEffect(() => {
    writeRecapPanelPref(recapExpanded);
  }, [recapExpanded]);
  // Manage-templates modal — opened from the embedded picker's
  // "Browse all" / "Create new" affordances so the user can manage
  // recap templates straight from the sidebar without navigating
  // away to Settings.
  const [templateModalOpen, setTemplateModalOpen] = useState(false);
  const [templateModalCreate, setTemplateModalCreate] = useState(false);
  const [recapTemplateError, setRecapTemplateError] = useState<string | null>(null);

  /**
   * LUM-0270 — macOS refused system-audio capture when the box was switched on
   * outside a recording. Local to this control: it is a fact about a setting
   * the user just changed, not about a session, so it must not be written into
   * the recording store where the live banner reads from.
   */
  const [systemAudioPreflight, setSystemAudioPreflight] = useState(false);

  const liveSession = status === 'recording' || status === 'paused';
  const lockInputs = liveSession;

  const patch = async (partial: Partial<Settings>) => {
    if (!settings) return;
    const prevCapture = settings.captureSystemAudio;
    const next = { ...settings, ...partial };
    await save(next);

    if (partial.captureSystemAudio === undefined || partial.captureSystemAudio === prevCapture) {
      return;
    }

    if (liveSession) {
      // LUM-0270: the recorder can refuse. Its answer also arrives as
      // `system-audio-live-changed`, which `useRecording` turns into
      // `systemAudioWarning` for the live banner; this call is no longer typed
      // `<void>` so the refusal is not thrown away here either.
      await invokeWithFeedback<{
        systemAudioActive: boolean;
        systemAudioWarning: string | null;
      }>('set_capture_system_audio_live', { enabled: next.captureSystemAudio });
      return;
    }

    // LUM-0270: outside a recording there is no recorder to ask, so ask macOS
    // directly. `check_screen_recording_permission` has existed — and said in
    // its own doc comment that it is "for the Settings UI to proactively guide
    // the user" — since before this control shipped, and the Settings UI had
    // never called it. Turning the box on and finding out 39 minutes into a
    // meeting is the whole defect.
    if (!next.captureSystemAudio) {
      setSystemAudioPreflight(false);
      return;
    }
    const granted = await invokeWithFeedback<boolean>('check_screen_recording_permission');
    setSystemAudioPreflight(granted.ok && granted.data === false);
  };

  const refreshDevices = useCallback(() => {
    void invokeWithFeedback<AudioDeviceRow[]>('list_audio_input_devices').then((r) => {
      if (r.ok) setDevices(r.data ?? []);
    });
  }, []);

  // Fetch on mount, and re-fetch when the window regains focus so a mic
  // hot-plugged after the app loaded shows up (the list was previously fetched
  // once and never refreshed — LUM-0097).
  useEffect(() => {
    refreshDevices();
    window.addEventListener('focus', refreshDevices);
    return () => window.removeEventListener('focus', refreshDevices);
  }, [refreshDevices]);

  // A saved mic that has since disappeared would otherwise render as a blank
  // <select> value with no notice; surface it explicitly.
  const savedMic = settings?.micDevice ?? '';
  const savedMicMissing = savedMic !== '' && !devices.some((d) => d.name === savedMic);

  const labelCls = 'text-[9px] font-semibold uppercase tracking-[0.14em]';
  const selectCls =
    'glass-input w-full appearance-none rounded-lg px-2.5 py-1.5 pr-7 text-[11px] font-medium disabled:cursor-not-allowed disabled:opacity-40';

  return (
    <div className={`space-y-2 ${className}`.trim()}>
      <VendorIndicator />
      <div className="space-y-1">
        <div className={labelCls} style={{ color: 'var(--lumen-text-tertiary)' }}>
          Microphone
        </div>
        <div className="relative">
          <select
            value={settings?.micDevice ?? ''}
            onChange={(e) => void patch({ micDevice: e.target.value || null })}
            disabled={!settings || saving || lockInputs}
            className={selectCls}
            style={{ color: 'var(--lumen-text-secondary)' }}
            aria-label="Microphone input device"
          >
            <option value="">System default</option>
            {savedMicMissing && <option value={savedMic}>{savedMic} (not found)</option>}
            {devices.map((d) => (
              <option key={d.name} value={d.name}>
                {d.name}
                {d.isDefault ? ' (default)' : ''}
              </option>
            ))}
          </select>
          <div
            className="pointer-events-none absolute right-2 top-1/2 -translate-y-1/2"
            style={{ color: 'var(--lumen-text-muted)' }}
          >
            <svg className="h-3 w-3" viewBox="0 0 20 20" fill="currentColor" aria-hidden="true">
              <path
                fillRule="evenodd"
                d="M5.22 8.22a.75.75 0 0 1 1.06 0L10 11.94l3.72-3.72a.75.75 0 1 1 1.06 1.06l-4.25 4.25a.75.75 0 0 1-1.06 0L5.22 9.28a.75.75 0 0 1 0-1.06Z"
                clipRule="evenodd"
              />
            </svg>
          </div>
        </div>
        {savedMicMissing && (
          <p className="text-[10px]" style={{ color: 'var(--lumen-status-warn-text)' }}>
            Saved microphone “{savedMic}” isn’t available. Reconnect it or pick another.
          </p>
        )}
      </div>

      <div className="space-y-1">
        <div className={labelCls} style={{ color: 'var(--lumen-text-tertiary)' }}>
          Spoken language
        </div>
        <div className="relative">
          <select
            value={settings?.transcriptionLanguage ?? 'auto'}
            onChange={(e) => void patch({ transcriptionLanguage: e.target.value })}
            disabled={!settings || saving || lockInputs}
            className={selectCls}
            style={{ color: 'var(--lumen-text-secondary)' }}
            aria-label="Spoken language for transcription"
          >
            {TRANSCRIPTION_LANGUAGE_OPTIONS.map((o) => (
              <option key={o.value} value={o.value}>
                {o.label}
              </option>
            ))}
          </select>
          <div
            className="pointer-events-none absolute right-2 top-1/2 -translate-y-1/2"
            style={{ color: 'var(--lumen-text-muted)' }}
          >
            <svg className="h-3 w-3" viewBox="0 0 20 20" fill="currentColor" aria-hidden="true">
              <path
                fillRule="evenodd"
                d="M5.22 8.22a.75.75 0 0 1 1.06 0L10 11.94l3.72-3.72a.75.75 0 1 1 1.06 1.06l-4.25 4.25a.75.75 0 0 1-1.06 0L5.22 9.28a.75.75 0 0 1 0-1.06Z"
                clipRule="evenodd"
              />
            </svg>
          </div>
        </div>
        {(settings?.transcriptionLanguage ?? 'auto').toLowerCase() === 'auto' ? (
          <p
            className="text-[9px] leading-snug px-0.5"
            style={{ color: 'var(--lumen-text-muted)' }}
          >
            {TRANSCRIPTION_LANGUAGE_AUTO_HINT}
          </p>
        ) : null}
      </div>

      {/* Collapsible "Recap defaults" — language / template / length.
       *
       * These mirror the "First recap defaults" section in the Settings
       * page; both surfaces read and write the same `summaryTemplate`,
       * `summaryOutputLanguage`, `summaryDetailLevel` keys through the
       * shared settings store. When the user changes them here the
       * Settings page reflects the new value, and the SessionRecapTab
       * picks them up too (via its existing hydration: it falls back
       * to `settings.summary*` whenever a session's persisted summary
       * doesn't already carry an explicit override). Hidden by
       * default; the toggle persists in localStorage.
       */}
      <div className="space-y-1">
        <button
          type="button"
          onClick={() => setRecapExpanded((v) => !v)}
          aria-expanded={recapExpanded}
          aria-controls="sidebar-recap-defaults-panel"
          className="flex w-full items-center justify-between rounded-lg px-1.5 py-1 transition-colors hover:bg-[var(--lumen-hover-surface)]"
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          <span className={labelCls}>Recap defaults</span>
          <svg
            viewBox="0 0 20 20"
            fill="currentColor"
            aria-hidden="true"
            className={`h-3 w-3 transition-transform ${recapExpanded ? 'rotate-180' : ''}`}
          >
            <path
              fillRule="evenodd"
              d="M5.22 8.22a.75.75 0 0 1 1.06 0L10 11.94l3.72-3.72a.75.75 0 1 1 1.06 1.06l-4.25 4.25a.75.75 0 0 1-1.06 0L5.22 9.28a.75.75 0 0 1 0-1.06Z"
              clipRule="evenodd"
            />
          </svg>
        </button>
        {recapExpanded ? (
          <div id="sidebar-recap-defaults-panel" className="space-y-2 pt-1">
            <div className="space-y-1">
              <div className={labelCls} style={{ color: 'var(--lumen-text-tertiary)' }}>
                Recap language
              </div>
              <div className="relative">
                <select
                  value={settings?.summaryOutputLanguage ?? 'en'}
                  onChange={(e) => void patch({ summaryOutputLanguage: e.target.value })}
                  disabled={!settings || saving}
                  className={selectCls}
                  style={{ color: 'var(--lumen-text-secondary)' }}
                  aria-label="Default recap output language"
                >
                  {RECAP_LANGUAGE_OPTIONS.map((o) => (
                    <option key={o.value} value={o.value}>
                      {o.label}
                    </option>
                  ))}
                </select>
                <div
                  className="pointer-events-none absolute right-2 top-1/2 -translate-y-1/2"
                  style={{ color: 'var(--lumen-text-muted)' }}
                >
                  <svg
                    className="h-3 w-3"
                    viewBox="0 0 20 20"
                    fill="currentColor"
                    aria-hidden="true"
                  >
                    <path
                      fillRule="evenodd"
                      d="M5.22 8.22a.75.75 0 0 1 1.06 0L10 11.94l3.72-3.72a.75.75 0 1 1 1.06 1.06l-4.25 4.25a.75.75 0 0 1-1.06 0L5.22 9.28a.75.75 0 0 1 0-1.06Z"
                      clipRule="evenodd"
                    />
                  </svg>
                </div>
              </div>
            </div>

            <div className="space-y-1">
              <div className={labelCls} style={{ color: 'var(--lumen-text-tertiary)' }}>
                Recap template
              </div>
              <RecapTemplatePicker
                variant="settings"
                summaryCustomTemplates={settings?.summaryCustomTemplates ?? []}
                value={settings?.summaryTemplate || 'meeting'}
                onChange={(id) => {
                  if (id.startsWith('custom:')) {
                    const tid = id.slice('custom:'.length);
                    const selected = (settings?.summaryCustomTemplates ?? []).find(
                      (t) => t.id === tid
                    );
                    if (!selected || !isTemplateValid(selected)) {
                      setRecapTemplateError(INCOMPLETE_CUSTOM_RECAP_TEMPLATE_MSG);
                      return;
                    }
                  }
                  setRecapTemplateError(null);
                  void patch({ summaryTemplate: id });
                }}
                disabled={!settings || saving}
                onManageTemplates={(mode) => {
                  setRecapTemplateError(null);
                  setTemplateModalCreate(mode === 'create');
                  setTemplateModalOpen(true);
                }}
              />
              {recapTemplateError ? (
                <p
                  className="text-[10px] leading-snug pt-0.5"
                  style={{ color: 'var(--lumen-status-warn-text)' }}
                  role="alert"
                >
                  {recapTemplateError}
                </p>
              ) : null}
            </div>

            <div className="space-y-1">
              <div className={labelCls} style={{ color: 'var(--lumen-text-tertiary)' }}>
                Recap length
              </div>
              <div className="relative">
                <select
                  value={settings?.summaryDetailLevel ?? 'standard'}
                  onChange={(e) => void patch({ summaryDetailLevel: e.target.value })}
                  disabled={!settings || saving}
                  className={selectCls}
                  style={{ color: 'var(--lumen-text-secondary)' }}
                  aria-label="Default recap length"
                >
                  <option value="concise">Concise</option>
                  <option value="standard">Standard</option>
                  <option value="detailed">Detailed</option>
                </select>
                <div
                  className="pointer-events-none absolute right-2 top-1/2 -translate-y-1/2"
                  style={{ color: 'var(--lumen-text-muted)' }}
                >
                  <svg
                    className="h-3 w-3"
                    viewBox="0 0 20 20"
                    fill="currentColor"
                    aria-hidden="true"
                  >
                    <path
                      fillRule="evenodd"
                      d="M5.22 8.22a.75.75 0 0 1 1.06 0L10 11.94l3.72-3.72a.75.75 0 1 1 1.06 1.06l-4.25 4.25a.75.75 0 0 1-1.06 0L5.22 9.28a.75.75 0 0 1 0-1.06Z"
                      clipRule="evenodd"
                    />
                  </svg>
                </div>
              </div>
            </div>

            <p
              className="text-[9px] leading-snug px-0.5"
              style={{ color: 'var(--lumen-text-muted)' }}
            >
              Applied to new recaps. Existing recaps keep their own template, language, and length
              until you regenerate from the Recap tab.
            </p>
          </div>
        ) : null}
      </div>

      <label
        className="flex cursor-pointer items-center gap-2 rounded-lg px-2 py-1.5"
        style={{ background: 'var(--lumen-glass-fill)' }}
      >
        <input
          type="checkbox"
          checked={settings?.captureSystemAudio ?? false}
          onChange={(e) => void patch({ captureSystemAudio: e.target.checked })}
          disabled={!settings || saving}
          className="h-4 w-4 shrink-0 cursor-pointer accent-[color:var(--lumen-accent-from)] disabled:cursor-not-allowed disabled:opacity-40"
        />
        <span className="text-[11px]" style={{ color: 'var(--lumen-text-primary)' }}>
          Capture system audio
        </span>
      </label>

      {systemAudioPreflight ? (
        <SystemAudioNotice
          headline={SYSTEM_AUDIO_PREFLIGHT_HEADLINE}
          onDismiss={() => setSystemAudioPreflight(false)}
        />
      ) : null}

      {settings?.captureSystemAudio ? (
        <label
          className="flex cursor-pointer items-start gap-2 rounded-lg px-2 py-1.5"
          style={{ background: 'var(--lumen-input-fill)' }}
        >
          <input
            type="checkbox"
            checked={settings.meetingMutePrivacyEnabled}
            onChange={(e) => void patch({ meetingMutePrivacyEnabled: e.target.checked })}
            disabled={!settings || saving}
            className="mt-0.5 h-4 w-4 shrink-0 cursor-pointer accent-[color:var(--lumen-accent-from)] disabled:cursor-not-allowed disabled:opacity-40"
          />
          <span
            className="text-[10px] leading-snug"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            Respect meeting mute privacy: start Lumen&apos;s mic muted while system audio records
            others. Unmute Lumen only when you explicitly want your muted-in-meeting voice recorded.
          </span>
        </label>
      ) : null}

      {lockInputs && (
        <p className="text-[9px] leading-snug px-0.5" style={{ color: 'var(--lumen-text-muted)' }}>
          Microphone and spoken language apply when you start a new recording.
        </p>
      )}

      {settings && templateModalOpen ? (
        <SummaryTemplateManagerModal
          open={templateModalOpen}
          startCreate={templateModalCreate}
          onClose={() => {
            setTemplateModalOpen(false);
            setTemplateModalCreate(false);
          }}
          settings={settings}
          save={save}
          onApplyTemplate={(id) => {
            if (id.startsWith('custom:')) {
              const tid = id.slice('custom:'.length);
              const selected = (settings.summaryCustomTemplates ?? []).find((t) => t.id === tid);
              if (!selected || !isTemplateValid(selected)) {
                setRecapTemplateError(INCOMPLETE_CUSTOM_RECAP_TEMPLATE_MSG);
                return;
              }
            }
            setRecapTemplateError(null);
            void patch({ summaryTemplate: id });
            setTemplateModalOpen(false);
            setTemplateModalCreate(false);
          }}
        />
      ) : null}
    </div>
  );
}
