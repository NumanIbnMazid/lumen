import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';
import { error as logToFile } from '@tauri-apps/plugin-log';
import {
  Component,
  type ErrorInfo,
  type ReactNode,
  memo,
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
} from 'react';
import { useLocation } from 'react-router-dom';
import { AboutPanel } from '../components/AboutPanel.js';
import {
  AccentPicker,
  GlassLevelControl,
  TransparencySlider,
} from '../components/AppearancePanel.js';
import { CloudSyncSettingsPanel } from '../components/CloudSyncSettingsPanel.js';
import { DevicesSettingsPanel } from '../components/DevicesSettingsPanel.js';
import { HelpDiagnosticsPanel } from '../components/HelpDiagnosticsPanel.js';
import { ManagedConfigPanel } from '../components/ManagedConfigPanel.js';
import { PlanUsagePanel } from '../components/PlanUsagePanel.js';
import { RecapTemplatePicker } from '../components/RecapTemplatePicker.js';
import { SummaryTemplateManagerModal } from '../components/SummaryTemplateManagerModal.js';
import { ThemePicker } from '../components/ThemePicker.js';
import { PageHeader } from '../components/ui/index.js';
import { useCloudEntitlements } from '../hooks/useCloudEntitlements.js';
import { type Settings, normalizeSettingsInbound, useSettings } from '../hooks/useSettings.js';
import type { ThemeKey } from '../hooks/useTheme.js';
import { recordClientError } from '../lib/clientErrorBuffer.js';
import {
  clampTransparency,
  isAccentKey,
  isGlassLevel,
  resolvedThemeKey,
} from '../lib/documentTheme.js';
import {
  type SettingsTabId,
  focusCloudSyncConflictsSection,
  settingsTabFromLocation,
} from '../lib/settingsNavigation.js';
import {
  TRANSCRIPTION_LANGUAGE_AUTO_HINT,
  TRANSCRIPTION_LANGUAGE_OPTIONS,
} from '../lib/transcriptionLanguageOptions.js';
import { redactSensitive } from '../lib/userFacingError.js';

type SettingsErrorBoundaryState = { error: Error | null };

class SettingsErrorBoundary extends Component<{ children: ReactNode }, SettingsErrorBoundaryState> {
  override state: SettingsErrorBoundaryState = { error: null };

  static getDerivedStateFromError(error: Error): SettingsErrorBoundaryState {
    return { error };
  }

  override componentDidCatch(error: Error, info: ErrorInfo) {
    console.error('[lumen] Settings page error:', error, info.componentStack);
    const msg = redactSensitive(
      `Settings page error: ${error.message}\n${info.componentStack ?? ''}`
    );
    recordClientError(msg);
    void logToFile(msg).catch(() => {});
  }

  override render() {
    if (this.state.error) {
      return (
        <div className="flex min-h-[50vh] flex-col gap-4 px-8 py-10">
          <p className="text-base font-medium" style={{ color: 'var(--lumen-status-live-text)' }}>
            Settings couldn't load
          </p>
          <pre
            className="max-h-48 overflow-auto whitespace-pre-wrap break-words rounded-xl p-4 text-xs"
            style={{
              backgroundColor: 'var(--lumen-status-live-bg)',
              color: 'var(--lumen-status-live-text)',
              border: '1px solid var(--lumen-status-live-border)',
            }}
          >
            {this.state.error.message}
          </pre>
          <button
            type="button"
            className="lumen-interactive-hover self-start rounded-lg px-4 py-2 text-sm"
            style={{
              color: 'var(--lumen-text-primary)',
              backgroundColor: 'var(--lumen-hover-surface)',
              border: '1px solid var(--lumen-glass-border)',
            }}
            onClick={() => this.setState({ error: null })}
          >
            Try again
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}

const SETTINGS_TABS: { id: SettingsTabId; label: string; hint: string }[] = [
  { id: 'general', label: 'General', hint: 'Theme' },
  { id: 'cloudSync', label: 'Cloud & sync', hint: 'Account & library sync' },
  { id: 'devices', label: 'Devices', hint: 'Registered machines' },
  { id: 'transcription', label: 'Transcription', hint: 'Providers & API keys' },
  { id: 'recap', label: 'Recap', hint: 'AI recap engine & defaults' },
  { id: 'about', label: 'About', hint: 'Version & links' },
  { id: 'help', label: 'Help', hint: 'Diagnostics & report a problem' },
];

/**
 * Memoised tab strip — re-renders only when `activeTab` changes.
 *
 * The Settings form autosaves on every keystroke (see the debounced
 * `useEffect` that serialises `form`), which previously caused the tab
 * row to reconcile each character the user typed. On Windows WebView2
 * the dynamic inline `style={{ color, borderColor }}` writes for the
 * selected tab flickered visibly at typing cadence. Memoising the strip
 * + driving visuals from `data-active` + `.lumen-tab-underline` CSS
 * gives the compositor a stable rule, so WebView2 only repaints on real
 * tab changes.
 */
const SettingsTabStrip = memo(function SettingsTabStrip({
  activeTab,
  onSelect,
}: {
  activeTab: SettingsTabId;
  onSelect: (tab: SettingsTabId) => void;
}) {
  return (
    <nav
      className="flex flex-wrap gap-1 border-b pb-0"
      style={{ borderColor: 'var(--lumen-glass-border, rgba(255,255,255,0.08))' }}
      aria-label="Settings sections"
    >
      {SETTINGS_TABS.map((tab) => (
        <button
          key={tab.id}
          type="button"
          role="tab"
          aria-selected={activeTab === tab.id}
          data-active={activeTab === tab.id ? 'true' : 'false'}
          title={tab.hint}
          onClick={() => onSelect(tab.id)}
          className="lumen-tab-underline"
        >
          {tab.label}
        </button>
      ))}
    </nav>
  );
});

export function SettingsPage() {
  const location = useLocation();
  const { settings, saving, save } = useSettings();
  const { status: cloudStatus } = useCloudEntitlements();
  const cloudConfigured = Boolean(cloudStatus.apiBase);
  const managedRelease =
    import.meta.env.VITE_LUMEN_MANAGED_RELEASE === 'true' ||
    import.meta.env.VITE_LUMEN_MANAGED_RELEASE === '1';
  // Managed is the default model. In a managed/cloud context the own-key
  // surfaces appear ONLY when the user's entitlement grants bring-your-own-key
  // (a per-user permission set from the dashboard) — never because a key happens
  // to be present. A non-managed dev/self-host build with no cloud still shows
  // them, since local keys are the only transcription path there.
  const byokPermitted = Boolean(cloudStatus.entitlement?.byokEnabled);
  const hideByokKeys = (cloudConfigured || managedRelease) && !byokPermitted;
  const [form, setForm] = useState<Settings | null>(null);
  const [activeTab, setActiveTab] = useState<SettingsTabId>('general');
  const [activeTranscriptionBackend, setActiveTranscriptionBackend] = useState<string | null>(null);
  const [templateModalOpen, setTemplateModalOpen] = useState(false);
  const [templateModalCreate, setTemplateModalCreate] = useState(false);
  const lastSavedRef = useRef<string>('');
  const [localModelStatus, setLocalModelStatus] = useState<{
    state: string;
    tag?: string;
    path?: string;
    size_mb?: number;
    reason?: string;
  } | null>(null);
  const [moonshineModelStatus, setMoonshineModelStatus] = useState<{
    state: string;
    tag?: string;
    path?: string;
    reason?: string;
  } | null>(null);
  const [localDownloadProgress, setLocalDownloadProgress] = useState<{
    percent?: number;
    downloaded_bytes: number;
    total_bytes?: number;
  } | null>(null);
  const [moonshineDownloadProgress, setMoonshineDownloadProgress] = useState<{
    percent?: number;
    downloaded_bytes: number;
    total_bytes?: number;
  } | null>(null);
  const [localDownloading, setLocalDownloading] = useState(false);
  const [moonshineDownloading, setMoonshineDownloading] = useState(false);
  /** Always latest form for debounced save (avoids persisting a stale snapshot). */
  const formRef = useRef<Settings | null>(null);
  formRef.current = form;

  useEffect(() => {
    const tab = settingsTabFromLocation(location.search, location.hash, location.state);
    if (tab) setActiveTab(tab);
  }, [location.search, location.hash, location.state]);

  useEffect(() => {
    if (activeTab !== 'cloudSync' || location.hash !== '#cloud-sync-conflicts') return;
    const timer = window.setTimeout(() => focusCloudSyncConflictsSection(), 80);
    return () => window.clearTimeout(timer);
  }, [activeTab, location.hash]);

  useEffect(() => {
    let unlistenFn: (() => void) | null = null;

    const syncActiveBackend = () => {
      invoke<string | null>('get_active_transcription_backend')
        .then((backend) => setActiveTranscriptionBackend(backend ?? null))
        .catch(() => setActiveTranscriptionBackend(null));
    };

    syncActiveBackend();
    listen<string>('transcription-backend-changed', ({ payload }) => {
      setActiveTranscriptionBackend(payload ?? null);
    }).then((fn) => {
      unlistenFn = fn;
    });

    // Fallback sync in case this window misses an event.
    const timer = setInterval(syncActiveBackend, 1200);
    return () => {
      unlistenFn?.();
      clearInterval(timer);
    };
  }, []);

  // On-device model status + progress (LUM-0210/LUM-0211)
  useEffect(() => {
    if (activeTab !== 'transcription') return;
    const refresh = () => {
      invoke<{ state: string; tag?: string; path?: string; size_mb?: number; reason?: string }>(
        'get_local_model_status'
      )
        .then(setLocalModelStatus)
        .catch(() => {});
      invoke<{ state: string; tag?: string; path?: string; reason?: string }>(
        'get_moonshine_model_status',
        { lang: 'en', arch: 'medium_streaming' }
      )
        .then(setMoonshineModelStatus)
        .catch(() => {});
    };
    refresh();
    let unlistenProgress: (() => void) | null = null;
    let unlistenError: (() => void) | null = null;
    listen<{ vendor: string; downloaded_bytes: number; total_bytes?: number; percent?: number }>(
      'model-download-progress',
      ({ payload }) => {
        if (payload.vendor === 'local') setLocalDownloadProgress(payload);
        if (payload.vendor === 'moonshine') setMoonshineDownloadProgress(payload);
        if (payload.percent !== undefined && payload.percent >= 100) {
          // Re-check status on completion
          window.setTimeout(refresh, 600);
          if (payload.vendor === 'local') setLocalDownloading(false);
          if (payload.vendor === 'moonshine') setMoonshineDownloading(false);
        }
      }
    ).then((fn) => {
      unlistenProgress = fn;
    });
    listen<{ vendor: string; error: string }>('model-download-error', ({ payload }) => {
      if (payload.vendor === 'local') {
        setLocalDownloading(false);
        setLocalModelStatus((s) => (s ? { ...s, state: 'failed', reason: payload.error } : s));
      }
      if (payload.vendor === 'moonshine') {
        setMoonshineDownloading(false);
        setMoonshineModelStatus((s) => (s ? { ...s, state: 'failed', reason: payload.error } : s));
      }
    }).then((fn) => {
      unlistenError = fn;
    });
    const timer = window.setInterval(refresh, 8000);
    return () => {
      unlistenProgress?.();
      unlistenError?.();
      window.clearInterval(timer);
    };
  }, [activeTab]);

  const activeBackendEffective = activeTranscriptionBackend ?? '';
  const activeBackendLabel =
    activeBackendEffective === 'speechmatics' ? 'Speechmatics' : 'None (idle)';

  useEffect(() => {
    if (!settings || form) return;
    try {
      const normalized = normalizeSettingsInbound({
        ...settings,
        summaryCustomTemplates: settings.summaryCustomTemplates ?? [],
      });
      try {
        lastSavedRef.current = JSON.stringify(normalized);
      } catch {
        lastSavedRef.current = '';
      }
      setForm(normalized);
    } catch (e) {
      console.error('[lumen] normalize settings failed:', e);
      void invoke<Settings>('get_settings')
        .then((raw) => {
          const normalized = normalizeSettingsInbound({
            ...raw,
            summaryCustomTemplates: raw.summaryCustomTemplates ?? [],
          });
          try {
            lastSavedRef.current = JSON.stringify(normalized);
          } catch {
            lastSavedRef.current = '';
          }
          setForm(normalized);
        })
        .catch((err) => console.error('[lumen] settings reload after normalize failed:', err));
    }
  }, [settings, form]);

  const set = useCallback(<K extends keyof Settings>(key: K, value: Settings[K]) => {
    setForm((f) => (f ? { ...f, [key]: value } : f));
  }, []);

  const pickRecordingsFolder = useCallback(async () => {
    try {
      const trimmed = formRef.current?.recordingsDirectory?.trim();
      const selected = await open({
        directory: true,
        multiple: false,
        title: 'Choose recordings folder',
        ...(trimmed && trimmed.length > 0 ? { defaultPath: trimmed } : {}),
      });
      if (typeof selected === 'string' && selected.length > 0) {
        set('recordingsDirectory', selected);
      }
    } catch (e) {
      console.error('[lumen] recordings folder picker failed:', e);
      const msg = redactSensitive(e instanceof Error ? e.message : String(e));
      recordClientError(`Recordings folder picker: ${msg}`);
      void logToFile(`Recordings folder picker failed: ${msg}`).catch(() => {});
    }
  }, [set]);

  useEffect(() => {
    if (!form) return;
    let serialized: string;
    try {
      serialized = JSON.stringify(form);
    } catch (e) {
      console.error('[lumen] settings form serialize failed:', e);
      return;
    }
    if (!serialized || serialized === lastSavedRef.current) return;

    const timer = window.setTimeout(() => {
      const payload = formRef.current;
      if (!payload) return;
      let snap: string;
      try {
        snap = JSON.stringify(payload);
      } catch (e) {
        console.error('[lumen] settings autosave serialize failed:', e);
        return;
      }
      if (snap === lastSavedRef.current) return;

      void save(payload)
        .then((saved) => {
          setForm((current) => {
            if (!current) return current;
            const merged = { ...current, configRevision: saved.configRevision };
            try {
              lastSavedRef.current = JSON.stringify(merged);
            } catch {
              lastSavedRef.current = '';
            }
            return merged;
          });
        })
        .catch((err) => {
          console.error('[lumen] settings autosave failed:', err);
        });
    }, 420);

    return () => window.clearTimeout(timer);
  }, [form, save]);

  if (!form) {
    return (
      <div className="flex min-h-[40vh] flex-col items-center justify-center px-8 py-12">
        <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
          Loading settings…
        </p>
      </div>
    );
  }

  return (
    <SettingsErrorBoundary>
      <div className="flex min-h-0 w-full flex-1 flex-col overflow-y-auto px-8 py-8">
        <div className="fade-up mx-auto max-w-xl space-y-8">
          <div>
            <PageHeader title="Settings" subtitle="Stored at ~/.lumen/config.json" />
            <p
              className="mt-3 flex flex-wrap items-center gap-x-4 gap-y-2 text-[10px] leading-snug"
              style={{ color: 'var(--lumen-text-muted)' }}
            >
              <span className="inline-flex items-center gap-1.5">
                <RequiredBadge />
                <span>
                  Needed for live captions, transcription, or recaps — leave blank only if you do
                  not use that feature.
                </span>
              </span>
              <span className="inline-flex items-center gap-1.5">
                <OptionalBadge />
                <span>Safe to skip; the app uses a built-in default.</span>
              </span>
            </p>
          </div>

          <SettingsTabStrip activeTab={activeTab} onSelect={setActiveTab} />

          <div className="mt-6 space-y-8">
            {activeTab === 'general' ? (
              <>
                <Section
                  title="Appearance"
                  description="Theme, glass material, and accent — synced across every Lumen window."
                >
                  <Field label="Theme" requirement="optional">
                    <ThemePicker
                      value={(form.theme as ThemeKey) || 'system'}
                      onChange={(t) => {
                        set('theme', t);
                        document.documentElement.setAttribute(
                          'data-theme',
                          resolveThemeForPreview(t)
                        );
                      }}
                    />
                  </Field>
                  <Field
                    label="Glass effect"
                    requirement="optional"
                    hint="Off keeps panels solid for maximum legibility"
                  >
                    <GlassLevelControl
                      value={isGlassLevel(form.glassLevel) ? form.glassLevel : 'standard'}
                      onChange={(level) => set('glassLevel', level)}
                    />
                  </Field>
                  <Field label="Transparency" requirement="optional">
                    <TransparencySlider
                      value={clampTransparency(form.panelTransparency)}
                      disabled={form.glassLevel === 'off'}
                      onChange={(t) => set('panelTransparency', t)}
                    />
                  </Field>
                  <Field label="Accent" requirement="optional">
                    <AccentPicker
                      value={isAccentKey(form.accent) ? form.accent : 'iris'}
                      onChange={(a) => set('accent', a)}
                    />
                  </Field>
                </Section>

                <PlanUsagePanel />

                <Section
                  title="Storage"
                  description="Encrypted session audio is stored on disk under this folder (one subfolder per session)."
                >
                  <Field
                    label="Recordings folder"
                    requirement="optional"
                    hint="Uses ~/.lumen/recordings when empty"
                  >
                    <div className="flex gap-2">
                      <input
                        type="text"
                        className="glass-input min-w-0 flex-1 rounded-xl px-3.5 py-2.5 font-mono text-sm outline-none focus:glass-input-focus"
                        style={{ color: 'var(--lumen-text-primary)' }}
                        placeholder="~/.lumen/recordings"
                        autoComplete="off"
                        spellCheck={false}
                        value={form.recordingsDirectory ?? ''}
                        onChange={(e) => set('recordingsDirectory', e.target.value)}
                        aria-label="Recordings folder path"
                      />
                      <button
                        type="button"
                        className="shrink-0 rounded-xl border px-3.5 py-2.5 text-sm font-medium outline-none transition-colors focus-visible:ring-2 focus-visible:ring-white/25"
                        style={{
                          borderColor: 'var(--lumen-glass-border)',
                          color: 'var(--lumen-text-primary)',
                          background: 'var(--lumen-glass-fill)',
                        }}
                        onClick={() => void pickRecordingsFolder()}
                      >
                        Browse…
                      </button>
                    </div>
                  </Field>
                  <p
                    className="text-[11px] leading-snug"
                    style={{ color: 'var(--lumen-text-muted)' }}
                  >
                    Leave empty to use <span className="font-mono">~/.lumen/recordings</span>.
                    Changing this only affects <strong className="font-medium">new</strong>{' '}
                    recordings; files already saved stay in their previous location.
                  </p>
                </Section>
              </>
            ) : null}

            {activeTab === 'cloudSync' ? <CloudSyncSettingsPanel /> : null}

            {activeTab === 'devices' ? <DevicesSettingsPanel /> : null}

            {activeTab === 'transcription' ? (
              <>
                {hideByokKeys ? <ManagedConfigPanel /> : null}
                <Section
                  title="Transcription"
                  description={
                    hideByokKeys
                      ? 'Spoken language for live captions and batch refinement. Vendor keys and regions are managed by your plan.'
                      : 'Speechmatics powers live captions and offline batch transcription after recording stops.'
                  }
                >
                  <Field
                    label="Spoken language"
                    requirement="optional"
                    hint="Live captions and batch transcription"
                  >
                    <select
                      className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                      style={{ color: 'var(--lumen-text-primary)' }}
                      value={form.transcriptionLanguage ?? 'auto'}
                      onChange={(e) => set('transcriptionLanguage', e.target.value)}
                    >
                      {TRANSCRIPTION_LANGUAGE_OPTIONS.map((o) => (
                        <option key={o.value} value={o.value}>
                          {o.label}
                        </option>
                      ))}
                    </select>
                  </Field>
                  {(form.transcriptionLanguage ?? 'auto').toLowerCase() === 'auto' ? (
                    <p
                      className="-mt-2 text-[11px] leading-snug"
                      style={{ color: 'var(--lumen-text-muted)' }}
                    >
                      {TRANSCRIPTION_LANGUAGE_AUTO_HINT}
                    </p>
                  ) : null}
                </Section>

                {hideByokKeys ? (
                  <Section
                    title="Live capture tuning"
                    description="Optional performance tweaks for fast talkers. Plan-managed quality and region settings apply automatically."
                  >
                    <p className="text-[11px]" style={{ color: 'var(--lumen-text-muted)' }}>
                      Live caption backend:{' '}
                      <span style={{ color: 'var(--lumen-text-secondary)' }}>
                        {activeBackendLabel}
                      </span>
                    </p>
                    <Field
                      label="Fast-speech catch-up"
                      requirement="optional"
                      hint="Lumen preserves every spoken word by default. Turn this on only when near-live captions matter more than transcribing the queued audio after a network or CPU slowdown."
                    >
                      <label className="mb-3 flex cursor-pointer items-center gap-2 text-sm">
                        <input
                          type="checkbox"
                          checked={form.liveTranscriptSkipToLiveEnabled === true}
                          onChange={(e) => set('liveTranscriptSkipToLiveEnabled', e.target.checked)}
                        />
                        <span style={{ color: 'var(--lumen-text-secondary)' }}>
                          Skip to live when uplink backlog grows
                        </span>
                      </label>
                      <div className="grid gap-3 sm:grid-cols-3">
                        <div>
                          <span
                            className="mb-1 block text-xs"
                            style={{ color: 'var(--lumen-text-secondary)' }}
                          >
                            Drop backlog after (s)
                          </span>
                          <select
                            className="glass-input w-full rounded-lg px-2 py-1.5 text-sm outline-none focus:glass-input-focus"
                            style={{ color: 'var(--lumen-text-primary)' }}
                            aria-label="Max uplink buffer (seconds)"
                            value={String(form.liveTranscriptUplinkMaxSeconds ?? 2)}
                            disabled={form.liveTranscriptSkipToLiveEnabled === false}
                            onChange={(e) =>
                              set('liveTranscriptUplinkMaxSeconds', Number(e.target.value))
                            }
                          >
                            <option value="1">1</option>
                            <option value="2">2</option>
                            <option value="3">3</option>
                            <option value="5">5</option>
                          </select>
                        </div>
                        <div>
                          <span
                            className="mb-1 block text-xs"
                            style={{
                              color:
                                form.liveTranscriptSkipToLiveEnabled === false
                                  ? 'var(--lumen-text-muted)'
                                  : 'var(--lumen-text-secondary)',
                            }}
                          >
                            Skip after backlog (s)
                          </span>
                          <select
                            className="glass-input w-full rounded-lg px-2 py-1.5 text-sm outline-none focus:glass-input-focus"
                            style={{
                              color:
                                form.liveTranscriptSkipToLiveEnabled === false
                                  ? 'var(--lumen-text-muted)'
                                  : 'var(--lumen-text-primary)',
                              opacity: form.liveTranscriptSkipToLiveEnabled === false ? 0.5 : 1,
                              cursor:
                                form.liveTranscriptSkipToLiveEnabled === false
                                  ? 'not-allowed'
                                  : 'default',
                            }}
                            aria-label="Skip after backlog (seconds)"
                            value={String(form.liveTranscriptSkipToLiveAfterSeconds ?? 1)}
                            onChange={(e) =>
                              set('liveTranscriptSkipToLiveAfterSeconds', Number(e.target.value))
                            }
                            disabled={form.liveTranscriptSkipToLiveEnabled === false}
                          >
                            <option value="0.5">0.5</option>
                            <option value="1">1</option>
                            <option value="1.5">1.5</option>
                            <option value="2">2</option>
                          </select>
                        </div>
                        <div>
                          <span
                            className="mb-1 block text-xs"
                            style={{
                              color:
                                form.liveTranscriptSkipToLiveEnabled === false
                                  ? 'var(--lumen-text-muted)'
                                  : 'var(--lumen-text-secondary)',
                            }}
                          >
                            Keep trailing audio (ms)
                          </span>
                          <select
                            className="glass-input w-full rounded-lg px-2 py-1.5 text-sm outline-none focus:glass-input-focus"
                            style={{
                              color:
                                form.liveTranscriptSkipToLiveEnabled === false
                                  ? 'var(--lumen-text-muted)'
                                  : 'var(--lumen-text-primary)',
                              opacity: form.liveTranscriptSkipToLiveEnabled === false ? 0.5 : 1,
                              cursor:
                                form.liveTranscriptSkipToLiveEnabled === false
                                  ? 'not-allowed'
                                  : 'default',
                            }}
                            aria-label="Keep trailing audio (milliseconds)"
                            value={String(form.liveTranscriptSkipToLiveKeepMs ?? 300)}
                            onChange={(e) =>
                              set('liveTranscriptSkipToLiveKeepMs', Number(e.target.value))
                            }
                            disabled={form.liveTranscriptSkipToLiveEnabled === false}
                          >
                            <option value="200">200</option>
                            <option value="300">300</option>
                            <option value="500">500</option>
                          </select>
                        </div>
                      </div>
                      <p className="mt-2 text-[11px]" style={{ color: 'var(--lumen-text-muted)' }}>
                        Defaults: 2 s buffer, skip after 1 s backlog, keep 300 ms. Takes effect on
                        the next recording.
                      </p>
                    </Field>
                  </Section>
                ) : (
                  <>
                    <Section
                      title="Live caption provider"
                      description="Which vendor streams your live captions. Speechmatics is the default; Soniox is a multilingual, code-switch-friendly alternative. Takes effect on the next recording — the active vendor is shown in the recording window."
                    >
                      <Field
                        label="Provider"
                        requirement="required"
                        hint="Post-meeting batch transcription is configured separately below."
                      >
                        <select
                          className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                          style={{ color: 'var(--lumen-text-primary)' }}
                          value={form.liveTranscriptionBackend || 'speechmatics'}
                          onChange={(e) => {
                            const v = e.target.value;
                            if (
                              v === 'soniox' ||
                              v === 'elevenlabs' ||
                              v === 'local' ||
                              v === 'moonshine'
                            ) {
                              set('liveTranscriptionBackend', v);
                            } else {
                              set('liveTranscriptionBackend', 'speechmatics');
                            }
                          }}
                        >
                          <option value="speechmatics">Speechmatics — default, low-latency</option>
                          <option value="soniox">
                            Soniox — multilingual, real-time code-switching
                          </option>
                          <option value="elevenlabs">
                            ElevenLabs — Scribe v2, ~150 ms, 90+ languages
                          </option>
                          <option value="local">
                            On-device (Lumen Local) — no network, no cost
                          </option>
                          <option value="moonshine">
                            On-device — Moonshine — streaming, no network
                          </option>
                        </select>
                      </Field>

                      {form.liveTranscriptionBackend === 'soniox' && (
                        <Field
                          label="Soniox API key"
                          requirement="required"
                          hint="Used only for live captions while Soniox is the selected provider. Kept on this device — never synced to the cloud."
                        >
                          <input
                            type="password"
                            className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm placeholder-white/30 outline-none focus:glass-input-focus"
                            style={{ color: 'var(--lumen-text-primary)' }}
                            placeholder="…"
                            value={form.sonioxApiKey ?? ''}
                            onChange={(e) => set('sonioxApiKey', e.target.value || null)}
                          />
                        </Field>
                      )}

                      {form.liveTranscriptionBackend === 'elevenlabs' && (
                        <Field
                          label="ElevenLabs API key"
                          requirement="required"
                          hint="Used only for live captions while ElevenLabs is the selected provider. Kept on this device — never synced to the cloud. Note: Scribe realtime has no speaker diarization."
                        >
                          <input
                            type="password"
                            className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm placeholder-white/30 outline-none focus:glass-input-focus"
                            style={{ color: 'var(--lumen-text-primary)' }}
                            placeholder="…"
                            value={form.elevenlabsApiKey ?? ''}
                            onChange={(e) => set('elevenlabsApiKey', e.target.value || null)}
                          />
                        </Field>
                      )}

                      {(form.liveTranscriptionBackend === 'local' ||
                        form.liveTranscriptionBackend === 'moonshine') && (
                        <div className="space-y-3 rounded-xl border border-white/10 bg-white/[0.03] p-4 text-sm">
                          <div
                            className="font-medium"
                            style={{ color: 'var(--lumen-text-primary)' }}
                          >
                            {form.liveTranscriptionBackend === 'local'
                              ? 'On-device (Lumen Local)'
                              : 'On-device — Moonshine'}
                          </div>
                          <p
                            className="text-xs leading-relaxed"
                            style={{ color: 'var(--lumen-text-tertiary)' }}
                          >
                            No API key, no network. Audio never leaves this machine. Speaker
                            attribution uses the local acoustic timeline (no vendor diarization).
                            {form.liveTranscriptionBackend === 'moonshine'
                              ? ' English MIT model; non-English Moonshine models are non-commercial.'
                              : ' Language coverage and WER pending LUM-0210 Phase 0.'}
                          </p>
                          {/* Model download status + progress (LUM-0210/LUM-0211) */}
                          {form.liveTranscriptionBackend === 'local' ? (
                            <OnDeviceModelBlock
                              vendor="local"
                              displayName="Lumen Local"
                              status={localModelStatus}
                              progress={localDownloadProgress}
                              downloading={localDownloading}
                              onDownload={() => {
                                setLocalDownloading(true);
                                setLocalDownloadProgress({
                                  downloaded_bytes: 0,
                                  percent: 0,
                                });
                                invoke('download_local_model').catch((e) => {
                                  setLocalDownloading(false);
                                  setLocalModelStatus((s) => ({
                                    ...(s ?? { state: 'failed' }),
                                    state: 'failed',
                                    reason: String(e),
                                  }));
                                });
                              }}
                            />
                          ) : (
                            <OnDeviceModelBlock
                              vendor="moonshine"
                              displayName="Moonshine"
                              status={moonshineModelStatus}
                              progress={moonshineDownloadProgress}
                              downloading={moonshineDownloading}
                              onDownload={() => {
                                setMoonshineDownloading(true);
                                setMoonshineDownloadProgress({
                                  downloaded_bytes: 0,
                                  percent: 0,
                                });
                                invoke('download_moonshine_model', {
                                  lang: 'en',
                                  arch: 'medium_streaming',
                                }).catch((e) => {
                                  setMoonshineDownloading(false);
                                  setMoonshineModelStatus((s) => ({
                                    ...(s ?? { state: 'failed' }),
                                    state: 'failed',
                                    reason: String(e),
                                  }));
                                });
                              }}
                            />
                          )}
                        </div>
                      )}
                    </Section>

                    <Section
                      title="Speechmatics"
                      description="Live WebSocket captions and Speechmatics batch jobs share this key. Regions are scoped to your Speechmatics portal."
                    >
                      <Field
                        label="API key"
                        requirement="required"
                        hint="WebSocket captions + Speechmatics batch when it's the batch provider"
                      >
                        <input
                          type="password"
                          className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm placeholder-white/30 outline-none focus:glass-input-focus"
                          style={{ color: 'var(--lumen-text-primary)' }}
                          placeholder="…"
                          value={form.speechmaticsApiKey ?? ''}
                          onChange={(e) => set('speechmaticsApiKey', e.target.value || null)}
                        />
                        <p
                          className="mt-1 text-[11px]"
                          style={{ color: 'var(--lumen-text-muted)' }}
                        >
                          Live caption backend:{' '}
                          <span style={{ color: 'var(--lumen-text-secondary)' }}>
                            {activeBackendLabel}
                          </span>
                        </p>
                      </Field>

                      <Field
                        label="Portal region"
                        requirement="required"
                        hint="Must match API key issuance (wrong region → HTTP 401). Pick the geographically closest region — live caption lag is dominated by network round-trip to Speechmatics."
                      >
                        <select
                          className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                          style={{ color: 'var(--lumen-text-primary)' }}
                          value={form.speechmaticsRegion || 'eu1'}
                          onChange={(e) => set('speechmaticsRegion', e.target.value)}
                        >
                          <option value="eu1">EU (eu1) — best for Europe</option>
                          <option value="eu2">EU West (eu2) — best for Western Europe</option>
                          <option value="us1">US East (us1) — best for North America</option>
                          <option value="us2">US West (us2) — best for North America</option>
                          <option value="uk">UK (uk) — best for UK / Ireland</option>
                          <option value="au1">Australia (au1) — best for Asia / Oceania</option>
                        </select>
                        <p
                          className="mt-1 text-[11px]"
                          style={{ color: 'var(--lumen-text-muted)' }}
                        >
                          If your live transcript feels laggy: the wrong region adds 200-400 ms of
                          round-trip on every caption. From South / Southeast Asia or Oceania,
                          switching to <code>au1</code> typically saves ~250 ms versus{' '}
                          <code>eu1</code>.
                        </p>
                      </Field>

                      <Field
                        label="Transcript mode"
                        requirement="optional"
                        hint="Trade caption latency for transcription accuracy. Takes effect on the next recording."
                      >
                        <select
                          className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                          style={{ color: 'var(--lumen-text-primary)' }}
                          value={form.liveTranscriptMode || 'accuracy'}
                          onChange={(e) => {
                            const v = e.target.value;
                            set(
                              'liveTranscriptMode',
                              v === 'balanced' || v === 'accuracy' ? v : 'speed'
                            );
                          }}
                        >
                          <option value="speed">Speed — low-latency captions (default)</option>
                          <option value="balanced">
                            Balanced — slightly longer finalisation for cleaner wording
                          </option>
                          <option value="accuracy">
                            Accuracy — most accurate transcription, larger caption chunks
                          </option>
                        </select>
                        <p
                          className="mt-1 text-[11px]"
                          style={{ color: 'var(--lumen-text-muted)' }}
                        >
                          Speed keeps the current ~0.7&nbsp;s finalisation. Accuracy lets
                          Speechmatics take up to ~3–4&nbsp;s on ambiguous speech for the best
                          wording — partials still stream at ~150&nbsp;ms regardless.
                        </p>
                      </Field>

                      <Field
                        label="Live caption quality"
                        requirement="optional"
                        hint="Speechmatics operating point for live captions. Takes effect on the next recording."
                      >
                        <select
                          className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                          style={{ color: 'var(--lumen-text-primary)' }}
                          value={form.liveCaptionMode || 'enhanced'}
                          onChange={(e) => {
                            const v = e.target.value;
                            set('liveCaptionMode', v === 'standard' ? 'standard' : 'enhanced');
                          }}
                        >
                          <option value="enhanced">
                            Enhanced — stable, well-segmented captions (recommended)
                          </option>
                          <option value="standard">
                            Standard — faster final output, more partial rewrites
                          </option>
                        </select>
                        <p
                          className="mt-1 text-[11px]"
                          style={{ color: 'var(--lumen-text-muted)' }}
                        >
                          Enhanced produces smoother live captions with fewer wording retractions.
                          Standard may feel faster but partials often change wording before
                          finalising.
                        </p>
                      </Field>

                      <Field
                        label="Speaker match strictness"
                        requirement="optional"
                        hint="How eagerly Speechmatics matches live speech to enrolled voices. Higher = stricter (fewer false matches when voices sound similar). Takes effect on the next recording."
                      >
                        <div className="flex items-center gap-3">
                          <input
                            type="range"
                            min={60}
                            max={95}
                            step={1}
                            value={Math.round((form.speakerMatchThreshold ?? 0.82) * 100)}
                            onChange={(e) =>
                              set('speakerMatchThreshold', Number(e.target.value) / 100)
                            }
                            className="min-w-0 flex-1 cursor-pointer"
                            aria-valuemin={0.6}
                            aria-valuemax={0.95}
                            aria-valuenow={form.speakerMatchThreshold ?? 0.82}
                          />
                          <span
                            className="w-12 shrink-0 text-right font-mono text-sm tabular-nums"
                            style={{ color: 'var(--lumen-text-secondary)' }}
                          >
                            {(form.speakerMatchThreshold ?? 0.82).toFixed(2)}
                          </span>
                        </div>
                        <p
                          className="mt-1 text-[11px]"
                          style={{ color: 'var(--lumen-text-muted)' }}
                        >
                          Default 0.82. Raise toward 0.90–0.95 if different speakers are still being
                          labelled as the same person. Lower only if confirmed voices are not
                          recognised across meetings.
                        </p>
                      </Field>

                      <Field
                        label="Maximum speakers"
                        requirement="optional"
                        hint="Upper bound on distinct new speakers diarization may detect in one session. Voices recognised from your library don't count against it. Takes effect on the next recording."
                      >
                        <div className="flex items-center gap-3">
                          <input
                            type="range"
                            min={2}
                            max={20}
                            step={1}
                            value={form.maxSpeakers ?? 10}
                            onChange={(e) => set('maxSpeakers', Number(e.target.value))}
                            className="min-w-0 flex-1 cursor-pointer"
                            aria-valuemin={2}
                            aria-valuemax={20}
                            aria-valuenow={form.maxSpeakers ?? 10}
                          />
                          <span
                            className="w-12 shrink-0 text-right font-mono text-sm tabular-nums"
                            style={{ color: 'var(--lumen-text-secondary)' }}
                          >
                            {form.maxSpeakers ?? 10}
                          </span>
                        </div>
                        <p
                          className="mt-1 text-[11px]"
                          style={{ color: 'var(--lumen-text-muted)' }}
                        >
                          Default 10. Set close to your typical meeting size — a tighter cap
                          directly prevents one person fanning out into several "Speaker N" entries.
                        </p>
                      </Field>

                      <Field
                        label="Automatic batch after stop"
                        requirement="optional"
                        hint="Default off. Runs Speechmatics batch only when the meeting has no live transcript; explicit re-transcribe actions are separate."
                      >
                        <label className="mb-2 flex cursor-pointer items-start gap-2 text-sm">
                          <input
                            type="checkbox"
                            checked={form.postMeetingBatchEnabled === true}
                            onChange={(e) => set('postMeetingBatchEnabled', e.target.checked)}
                            className="mt-0.5"
                          />
                          <span style={{ color: 'var(--lumen-text-secondary)' }}>
                            Run a post-meeting batch transcription automatically when live captions
                            did not produce a transcript.
                          </span>
                        </label>
                        <p
                          className="mt-1 text-[11px]"
                          style={{ color: 'var(--lumen-text-muted)' }}
                        >
                          Keep this off to avoid surprise Speechmatics cost. You can still manually
                          re-transcribe from a session when needed.
                        </p>
                      </Field>

                      <Field
                        label="Batch transcription quality"
                        requirement="optional"
                        hint="Speechmatics operating point for post-meeting batch refinement. Takes effect on the next recording."
                      >
                        <select
                          className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                          style={{ color: 'var(--lumen-text-primary)' }}
                          value={form.batchTranscriptionMode || 'enhanced'}
                          onChange={(e) => {
                            const v = e.target.value;
                            set(
                              'batchTranscriptionMode',
                              v === 'standard' ? 'standard' : 'enhanced'
                            );
                          }}
                        >
                          <option value="enhanced">
                            Enhanced — higher quality, better diarization (recommended)
                          </option>
                          <option value="standard">
                            Standard — faster processing, slightly lower accuracy
                          </option>
                        </select>
                        <p
                          className="mt-1 text-[11px]"
                          style={{ color: 'var(--lumen-text-muted)' }}
                        >
                          Enhanced delivers the best transcription quality for your durable
                          transcript. Standard processes faster but may miss subtle wording or
                          speaker distinctions.
                        </p>
                      </Field>

                      <Field
                        label="Fast-speech catch-up"
                        requirement="optional"
                        hint="Lumen preserves every spoken word by default. Turn this on only when near-live captions matter more than transcribing the queued audio after a network or CPU slowdown."
                      >
                        <label className="mb-3 flex cursor-pointer items-center gap-2 text-sm">
                          <input
                            type="checkbox"
                            checked={form.liveTranscriptSkipToLiveEnabled === true}
                            onChange={(e) =>
                              set('liveTranscriptSkipToLiveEnabled', e.target.checked)
                            }
                          />
                          <span style={{ color: 'var(--lumen-text-secondary)' }}>
                            Skip to live when uplink backlog grows
                          </span>
                        </label>
                        <div className="grid gap-3 sm:grid-cols-3">
                          <div>
                            <span
                              className="mb-1 block text-xs"
                              style={{ color: 'var(--lumen-text-secondary)' }}
                            >
                              Drop backlog after (s)
                            </span>
                            <select
                              className="glass-input w-full rounded-lg px-2 py-1.5 text-sm outline-none focus:glass-input-focus"
                              style={{ color: 'var(--lumen-text-primary)' }}
                              aria-label="Max uplink buffer (seconds)"
                              value={String(form.liveTranscriptUplinkMaxSeconds ?? 2)}
                              disabled={form.liveTranscriptSkipToLiveEnabled === false}
                              onChange={(e) =>
                                set('liveTranscriptUplinkMaxSeconds', Number(e.target.value))
                              }
                            >
                              <option value="1">1</option>
                              <option value="2">2</option>
                              <option value="3">3</option>
                              <option value="5">5</option>
                            </select>
                          </div>
                          <div>
                            <span
                              className="mb-1 block text-xs"
                              style={{
                                color:
                                  form.liveTranscriptSkipToLiveEnabled === false
                                    ? 'var(--lumen-text-muted)'
                                    : 'var(--lumen-text-secondary)',
                              }}
                            >
                              Skip after backlog (s)
                            </span>
                            <select
                              className="glass-input w-full rounded-lg px-2 py-1.5 text-sm outline-none focus:glass-input-focus"
                              style={{
                                color:
                                  form.liveTranscriptSkipToLiveEnabled === false
                                    ? 'var(--lumen-text-muted)'
                                    : 'var(--lumen-text-primary)',
                                opacity: form.liveTranscriptSkipToLiveEnabled === false ? 0.5 : 1,
                                cursor:
                                  form.liveTranscriptSkipToLiveEnabled === false
                                    ? 'not-allowed'
                                    : 'default',
                              }}
                              aria-label="Skip after backlog (seconds)"
                              value={String(form.liveTranscriptSkipToLiveAfterSeconds ?? 1)}
                              onChange={(e) =>
                                set('liveTranscriptSkipToLiveAfterSeconds', Number(e.target.value))
                              }
                              disabled={form.liveTranscriptSkipToLiveEnabled === false}
                            >
                              <option value="0.5">0.5</option>
                              <option value="1">1</option>
                              <option value="1.5">1.5</option>
                              <option value="2">2</option>
                            </select>
                          </div>
                          <div>
                            <span
                              className="mb-1 block text-xs"
                              style={{
                                color:
                                  form.liveTranscriptSkipToLiveEnabled === false
                                    ? 'var(--lumen-text-muted)'
                                    : 'var(--lumen-text-secondary)',
                              }}
                            >
                              Keep trailing audio (ms)
                            </span>
                            <select
                              className="glass-input w-full rounded-lg px-2 py-1.5 text-sm outline-none focus:glass-input-focus"
                              style={{
                                color:
                                  form.liveTranscriptSkipToLiveEnabled === false
                                    ? 'var(--lumen-text-muted)'
                                    : 'var(--lumen-text-primary)',
                                opacity: form.liveTranscriptSkipToLiveEnabled === false ? 0.5 : 1,
                                cursor:
                                  form.liveTranscriptSkipToLiveEnabled === false
                                    ? 'not-allowed'
                                    : 'default',
                              }}
                              aria-label="Keep trailing audio (milliseconds)"
                              value={String(form.liveTranscriptSkipToLiveKeepMs ?? 300)}
                              onChange={(e) =>
                                set('liveTranscriptSkipToLiveKeepMs', Number(e.target.value))
                              }
                              disabled={form.liveTranscriptSkipToLiveEnabled === false}
                            >
                              <option value="200">200</option>
                              <option value="300">300</option>
                              <option value="500">500</option>
                            </select>
                          </div>
                        </div>
                        <p
                          className="mt-2 text-[11px]"
                          style={{ color: 'var(--lumen-text-muted)' }}
                        >
                          Defaults: 2 s buffer, skip after 1 s backlog, keep 300 ms. Takes effect on
                          the next recording.
                        </p>
                      </Field>
                    </Section>

                    <Section
                      title="AssemblyAI"
                      description="Recap text is generated through AssemblyAI's LLM Gateway (not on Speechmatics servers)."
                    >
                      <Field
                        label="API key"
                        requirement="required"
                        hint="Used for session recaps via the LLM Gateway"
                      >
                        <input
                          type="password"
                          className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm placeholder-white/30 outline-none focus:glass-input-focus"
                          style={{ color: 'var(--lumen-text-primary)' }}
                          placeholder="…"
                          value={form.assemblyAiApiKey ?? ''}
                          onChange={(e) => set('assemblyAiApiKey', e.target.value || null)}
                        />
                      </Field>
                    </Section>
                  </>
                )}
                <Section
                  title="On-device models"
                  description="Download once to transcribe with no network. Models are cached in ~/.lumen/models/ — Lumen Local ~85 MB, Moonshine ~250 MB (medium streaming). Download before selecting them in Live caption provider or Vendor Routing; otherwise sessions show a clear error instead of a transcript."
                >
                  <OnDeviceModelBlock
                    vendor="local"
                    displayName="Lumen Local"
                    status={localModelStatus}
                    progress={localDownloadProgress}
                    downloading={localDownloading}
                    onDownload={() => {
                      setLocalDownloading(true);
                      setLocalDownloadProgress({ downloaded_bytes: 0, percent: 0 });
                      invoke('download_local_model').catch((e) => {
                        setLocalDownloading(false);
                        setLocalModelStatus((s) => ({
                          ...(s ?? { state: 'failed' }),
                          state: 'failed',
                          reason: String(e),
                        }));
                      });
                    }}
                  />
                  <OnDeviceModelBlock
                    vendor="moonshine"
                    displayName="Moonshine"
                    status={moonshineModelStatus}
                    progress={moonshineDownloadProgress}
                    downloading={moonshineDownloading}
                    onDownload={() => {
                      setMoonshineDownloading(true);
                      setMoonshineDownloadProgress({ downloaded_bytes: 0, percent: 0 });
                      invoke('download_moonshine_model', {
                        lang: 'en',
                        arch: 'medium_streaming',
                      }).catch((e) => {
                        setMoonshineDownloading(false);
                        setMoonshineModelStatus((s) => ({
                          ...(s ?? { state: 'failed' }),
                          state: 'failed',
                          reason: String(e),
                        }));
                      });
                    }}
                  />
                </Section>
              </>
            ) : null}

            {activeTab === 'recap' ? (
              <>
                {hideByokKeys ? <ManagedConfigPanel /> : null}
                {!hideByokKeys ? (
                  <>
                    <Section
                      title="Recap engine"
                      description='First recap after recording uses defaults below plus "Recap defaults". Regenerate uses the Session Recap tab (template, language, detail). Recaps use AssemblyAI LLM Gateway.'
                    >
                      <Field
                        label="LLM Gateway model"
                        requirement="optional"
                        hint='AssemblyAI model slug (default "gpt-5-nano"); check AssemblyAI docs for current ids'
                      >
                        <input
                          type="text"
                          className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm outline-none focus:glass-input-focus"
                          style={{ color: 'var(--lumen-text-primary)' }}
                          value={form.assemblyAiLlmGatewayModel}
                          onChange={(e) => set('assemblyAiLlmGatewayModel', e.target.value)}
                        />
                      </Field>
                      <Field
                        label="LLM Gateway region"
                        requirement="optional"
                        hint="API host locality"
                      >
                        <select
                          className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                          style={{ color: 'var(--lumen-text-primary)' }}
                          value={form.assemblyAiLlmGatewayRegion}
                          onChange={(e) => set('assemblyAiLlmGatewayRegion', e.target.value)}
                        >
                          <option value="us">United States</option>
                          <option value="eu">European Union</option>
                        </select>
                      </Field>
                    </Section>

                    <Section
                      title="AI Assistant"
                      description="Chat with the AI inside any session to ask questions about the transcript. Uses the same AssemblyAI LLM Gateway as recaps."
                    >
                      <Field
                        label="Chat model"
                        requirement="optional"
                        hint="AssemblyAI model slug for chat (default: gemini-2.5-flash-lite)"
                      >
                        <input
                          type="text"
                          className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm outline-none focus:glass-input-focus"
                          style={{ color: 'var(--lumen-text-primary)' }}
                          value={form.chatModel}
                          onChange={(e) => set('chatModel', e.target.value)}
                        />
                      </Field>
                    </Section>
                  </>
                ) : null}

                <Section
                  title="First recap defaults"
                  description="Used only for the first automatic recap after you stop recording until you trigger Regenerate — then the Recap tab's template, language, and detail controls apply."
                >
                  <Field
                    label="Recap template"
                    requirement="optional"
                    hint="Default vs Personal — same searchable picker as on the session Recap tab"
                  >
                    <RecapTemplatePicker
                      variant="settings"
                      summaryCustomTemplates={form.summaryCustomTemplates ?? []}
                      value={form.summaryTemplate || 'meeting'}
                      onChange={(id) => set('summaryTemplate', id)}
                      onManageTemplates={(mode) => {
                        setTemplateModalCreate(mode === 'create');
                        setTemplateModalOpen(true);
                      }}
                    />
                  </Field>

                  <Field
                    label="Recap prose language"
                    requirement="optional"
                    hint="ISO language target for recap text"
                  >
                    <select
                      className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                      style={{ color: 'var(--lumen-text-primary)' }}
                      value={form.summaryOutputLanguage}
                      onChange={(e) => set('summaryOutputLanguage', e.target.value)}
                    >
                      <option value="en">English</option>
                      <option value="es">Español</option>
                      <option value="fr">Français</option>
                      <option value="de">Deutsch</option>
                      <option value="bn">বাংলা</option>
                      <option value="hi">हिन्दी</option>
                      <option value="ja">日本語</option>
                      <option value="zh">中文</option>
                      <option value="pt">Português</option>
                      <option value="ar">العربية</option>
                      <option value="ru">Русский</option>
                    </select>
                  </Field>

                  <Field
                    label="Recap length"
                    requirement="optional"
                    hint="Brief vs detailed structured recap prompts"
                  >
                    <select
                      className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                      style={{ color: 'var(--lumen-text-primary)' }}
                      value={form.summaryDetailLevel}
                      onChange={(e) => set('summaryDetailLevel', e.target.value)}
                    >
                      <option value="concise">Concise</option>
                      <option value="standard">Standard</option>
                      <option value="detailed">Detailed</option>
                    </select>
                  </Field>
                </Section>
              </>
            ) : null}

            {activeTab === 'about' ? <AboutPanel /> : null}

            {activeTab === 'help' ? <HelpDiagnosticsPanel /> : null}

            <div className="pb-2 pt-2 text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
              {saving ? 'Saving changes…' : 'Changes are auto-saved.'}
            </div>
          </div>
        </div>
        {form ? (
          <SummaryTemplateManagerModal
            open={templateModalOpen}
            startCreate={templateModalCreate}
            onClose={() => {
              setTemplateModalOpen(false);
              setTemplateModalCreate(false);
            }}
            settings={form}
            save={save}
            onApplyTemplate={(id) => {
              set('summaryTemplate', id);
              setTemplateModalOpen(false);
              setTemplateModalCreate(false);
            }}
          />
        ) : null}
      </div>
    </SettingsErrorBoundary>
  );
}

function resolveThemeForPreview(theme: ThemeKey): 'midnight' | 'eclipse' | 'daybreak' | 'aurora' {
  return resolvedThemeKey(theme);
}

function RequiredBadge() {
  return (
    <span
      className="shrink-0 rounded-md border px-1.5 py-0.5 text-[9px] font-bold uppercase tracking-wider"
      style={{
        borderColor: 'rgba(251, 191, 36, 0.45)',
        color: 'rgb(253, 230, 138)',
        background: 'rgba(245, 158, 11, 0.12)',
      }}
    >
      Required
    </span>
  );
}

function OptionalBadge() {
  return (
    <span
      className="shrink-0 rounded-md border px-1.5 py-0.5 text-[9px] font-semibold uppercase tracking-wider"
      style={{
        borderColor: 'var(--lumen-glass-border)',
        color: 'var(--lumen-text-muted)',
        background: 'var(--lumen-glass-fill)',
      }}
    >
      Optional
    </span>
  );
}

function Section({
  title,
  description,
  children,
}: {
  title: string;
  description?: string;
  children: ReactNode;
}) {
  return (
    <div className="space-y-4">
      <div>
        <h2
          className="text-xs font-semibold uppercase tracking-wider"
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          {title}
        </h2>
        {description ? (
          <p
            className="mt-1 max-w-prose text-[11px] leading-snug"
            style={{ color: 'var(--lumen-text-muted)' }}
          >
            {description}
          </p>
        ) : null}
      </div>
      <div className="glass rounded-2xl p-5 space-y-5">{children}</div>
    </div>
  );
}

function OnDeviceModelBlock({
  vendor,
  displayName,
  status,
  progress,
  downloading,
  onDownload,
}: {
  vendor: string;
  displayName: string;
  status: { state: string; tag?: string; path?: string; size_mb?: number; reason?: string } | null;
  progress: { percent?: number; downloaded_bytes: number; total_bytes?: number } | null;
  downloading: boolean;
  onDownload: () => void;
}) {
  const state = status?.state ?? 'loading';
  const isReady = state === 'ready';
  const isFailed = state === 'failed';
  const isNotDownloaded = state === 'not_downloaded';
  const sizeLabel =
    vendor === 'local'
      ? '85 MB'
      : status?.path?.includes('tiny')
        ? '40 MB'
        : status?.path?.includes('small')
          ? '130 MB'
          : '250 MB';
  const pct = progress?.percent ?? (downloading ? 0 : undefined);
  return (
    <div className="space-y-2 rounded-lg border border-white/5 bg-black/20 p-3">
      <div className="flex items-center justify-between">
        <span className="text-xs font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
          Model: {displayName} {status?.tag ? `(${status.tag})` : ''}
        </span>
        <span
          className="rounded-full px-2 py-0.5 text-[10px] font-semibold uppercase tracking-wider"
          style={{
            background: isReady
              ? 'rgba(34,197,94,0.15)'
              : isFailed
                ? 'rgba(239,68,68,0.15)'
                : 'rgba(251,191,36,0.15)',
            color: isReady
              ? 'rgb(134,239,172)'
              : isFailed
                ? 'rgb(252,165,165)'
                : 'rgb(253,230,138)',
            border: `1px solid ${isReady ? 'rgba(34,197,94,0.3)' : isFailed ? 'rgba(239,68,68,0.3)' : 'rgba(251,191,36,0.3)'}`,
          }}
        >
          {isReady
            ? 'Ready'
            : isFailed
              ? 'Failed'
              : isNotDownloaded
                ? 'Not downloaded'
                : 'Checking…'}
        </span>
      </div>
      {status?.path ? (
        <p className="truncate font-mono text-[10px]" style={{ color: 'var(--lumen-text-muted)' }}>
          {status.path}
        </p>
      ) : null}
      {isFailed && status?.reason ? (
        <p className="text-[11px]" style={{ color: 'rgb(252,165,165)' }}>
          {status.reason}
        </p>
      ) : null}
      {isNotDownloaded || isFailed ? (
        <p className="text-[11px]" style={{ color: 'var(--lumen-text-muted)' }}>
          Size ~{sizeLabel}. Download once, then transcribe with no network.
        </p>
      ) : null}
      {downloading && pct !== undefined ? (
        <div className="space-y-1">
          <div className="h-2 w-full overflow-hidden rounded-full bg-white/10">
            <div
              className="h-full rounded-full bg-white transition-all duration-200"
              style={{ width: `${Math.max(2, Math.min(100, pct))}%` }}
            />
          </div>
          <p className="text-[11px] tabular-nums" style={{ color: 'var(--lumen-text-muted)' }}>
            Downloading {displayName} — {pct!.toFixed(1)}%{' '}
            {progress && progress.total_bytes
              ? `(${(progress.downloaded_bytes / (1024 * 1024)).toFixed(1)} / ${(progress.total_bytes / (1024 * 1024)).toFixed(1)} MB)`
              : `(${(progress?.downloaded_bytes ?? 0) / (1024 * 1024)} MB)`}
          </p>
        </div>
      ) : null}
      <button
        type="button"
        className="w-full rounded-xl border px-3 py-2 text-sm font-medium outline-none transition-colors disabled:opacity-50"
        style={{
          borderColor: 'var(--lumen-glass-border)',
          color: 'var(--lumen-text-primary)',
          background: isReady ? 'rgba(34,197,94,0.08)' : 'var(--lumen-glass-fill)',
        }}
        disabled={downloading || isReady}
        onClick={onDownload}
      >
        {downloading
          ? 'Downloading…'
          : isReady
            ? 'Model ready ✓'
            : isFailed
              ? 'Retry download'
              : `Download ${displayName} (~${sizeLabel})`}
      </button>
      {isReady ? (
        <p className="text-[11px]" style={{ color: 'var(--lumen-text-muted)' }}>
          Model is ready. Select {displayName} in Live caption provider or Vendor Routing.
        </p>
      ) : null}
    </div>
  );
}

function Field({
  label,
  requirement,
  hint,
  children,
}: {
  label: string;
  requirement?: 'required' | 'optional';
  hint?: string;
  children: ReactNode;
}) {
  // Programmatically name the field's control for screen readers (WCAG 4.1.2). The
  // visible label is a `<span>`, not a `<label for>`, and the control is passed as
  // arbitrary children (sometimes alongside a description `<p>`), so we associate the
  // label with the first form control via `aria-labelledby`. Skips controls that
  // already carry their own name, and is a no-op when there's no control (e.g. a
  // read-only value row).
  const labelId = useId();
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const control = ref.current?.querySelector<HTMLElement>('input, select, textarea');
    if (
      control &&
      !control.getAttribute('aria-label') &&
      !control.getAttribute('aria-labelledby') &&
      !control.closest('label') // already implicitly named by a wrapping <label>
    ) {
      control.setAttribute('aria-labelledby', labelId);
    }
  });
  return (
    <div ref={ref} className="flex flex-col gap-1.5">
      <div className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1">
        <span className="flex min-w-0 flex-wrap items-center gap-2">
          <span
            id={labelId}
            className="text-xs font-medium uppercase tracking-wider"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            {label}
          </span>
          {requirement === 'required' ? <RequiredBadge /> : null}
          {requirement === 'optional' ? <OptionalBadge /> : null}
        </span>
        {hint ? (
          <span
            className="max-w-full shrink-0 text-right text-[10px] sm:max-w-[55%]"
            style={{ color: 'var(--lumen-text-muted)' }}
          >
            {hint}
          </span>
        ) : null}
      </div>
      {children}
    </div>
  );
}
