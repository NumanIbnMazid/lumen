import { invoke } from '@tauri-apps/api/core';
import { useState } from 'react';
import { FirstRunWizard } from './components/FirstRunWizard.js';
import { RecordingControls } from './components/RecordingControls.js';
import { RecordingPlayer } from './components/RecordingPlayer.js';
import { SettingsModal } from './components/SettingsModal.js';
import { SpeakerNameModal } from './components/SpeakerNameModal.js';
import { SummaryView } from './components/SummaryView.js';
import { TranscriptOverlay } from './components/TranscriptOverlay.js';
import { useMeetingFlow } from './hooks/useMeetingFlow.js';
import { useRecording } from './hooks/useRecording.js';
import { useSettings } from './hooks/useSettings.js';

const params = new URLSearchParams(window.location.search);
const isOverlay = params.has('overlay');

// ─── Captions button ────────────────────────────────────────────────────────

function CaptionsButton() {
  const [loading, setLoading] = useState(false);
  const open = async () => {
    setLoading(true);
    await (invoke('show_overlay_window') as Promise<void>).catch(() => {});
    setLoading(false);
  };
  return (
    <button
      type="button"
      onClick={() => void open()}
      disabled={loading}
      title="Show live captions window"
      className="glass flex items-center gap-2 rounded-full px-3.5 py-2 text-xs font-medium text-white/60 transition-all hover:bg-white/[0.08] hover:text-white active:scale-95 disabled:opacity-40"
    >
      {/* Caption / CC icon */}
      <svg viewBox="0 0 20 20" fill="none" className="h-3.5 w-3.5" aria-hidden="true">
        <rect x="2" y="5" width="16" height="10" rx="2" stroke="currentColor" strokeWidth="1.5" />
        <path
          d="M6 10.5h2M10 10.5h4M6 13h3M11 13h3"
          stroke="currentColor"
          strokeWidth="1.5"
          strokeLinecap="round"
        />
      </svg>
      Captions
    </button>
  );
}

// ─── Main app ────────────────────────────────────────────────────────────────

function MainApp() {
  const { status, meetingId, encryptedPath, ...recording } = useRecording();
  const { settings, saving, save } = useSettings();
  const [showSettings, setShowSettings] = useState(false);

  const flow = useMeetingFlow(
    status === 'stopped' ? meetingId : null,
    status === 'stopped' ? encryptedPath : null
  );

  const isActive = status === 'recording' || status === 'paused';
  const isStopped = status === 'stopped';
  const showPipeline = isStopped && flow.status !== 'idle';
  const showSummary =
    flow.status === 'done' && flow.summary && flow.meetingId && flow.encryptedPath;

  return (
    <div className="app-bg flex h-screen flex-col text-white/90 overflow-hidden">
      {/* ─── Header ─────────────────────────────────────────────────── */}
      <header className="flex shrink-0 items-center justify-between px-5 py-4">
        {/* Logo */}
        <div className="flex items-center gap-2.5">
          <div className="flex h-7 w-7 items-center justify-center rounded-lg bg-gradient-to-br from-indigo-400 to-fuchsia-500 shadow-lg shadow-indigo-500/30">
            <svg
              viewBox="0 0 24 24"
              fill="none"
              className="h-3.5 w-3.5 text-white"
              aria-hidden="true"
            >
              <path
                d="M12 3v2m0 14v2m9-9h-2M5 12H3m15.364-6.364l-1.414 1.414M6.05 17.95l-1.414 1.414m0-13.728l1.414 1.414m11.314 11.314l1.414 1.414"
                stroke="currentColor"
                strokeWidth="2"
                strokeLinecap="round"
              />
            </svg>
          </div>
          <span className="text-sm font-semibold tracking-tight">Lumen</span>
        </div>

        {/* Header actions */}
        <div className="flex items-center gap-2">
          {/* Captions button — only during an active recording */}
          {isActive && <CaptionsButton />}

          <button
            type="button"
            onClick={() => setShowSettings(true)}
            title="Settings"
            className="glass flex h-7 w-7 items-center justify-center rounded-full text-white/50 transition-colors hover:bg-white/[0.08] hover:text-white"
          >
            <svg viewBox="0 0 20 20" fill="currentColor" className="h-4 w-4" aria-hidden="true">
              <path
                fillRule="evenodd"
                d="M11.49 3.17c-.38-1.56-2.6-1.56-2.98 0a1.532 1.532 0 01-2.286.948c-1.372-.836-2.942.734-2.106 2.106.54.886.061 2.042-.947 2.287-1.561.379-1.561 2.6 0 2.978a1.532 1.532 0 01.947 2.287c-.836 1.372.734 2.942 2.106 2.106a1.532 1.532 0 012.287.947c.379 1.561 2.6 1.561 2.978 0a1.533 1.533 0 012.287-.947c1.372.836 2.942-.734 2.106-2.106a1.533 1.533 0 01.947-2.287c1.561-.379 1.561-2.6 0-2.978a1.532 1.532 0 01-.947-2.287c.836-1.372-.734-2.942-2.106-2.106a1.532 1.532 0 01-2.287-.947zM10 13a3 3 0 100-6 3 3 0 000 6z"
                clipRule="evenodd"
              />
            </svg>
          </button>
        </div>
      </header>

      {/* ─── Main ───────────────────────────────────────────────────── */}
      <main className="flex flex-1 flex-col items-center justify-center px-5 pb-6 overflow-hidden">
        {/* Recording / idle phase */}
        {!showPipeline && !showSummary && (
          <div className="fade-up w-full">
            <div className="glass rounded-2xl p-6">
              <RecordingControls />
            </div>

            {/* Post-stop: player + analyze */}
            {isStopped && encryptedPath && meetingId && (
              <div className="fade-up mt-4 space-y-3">
                <div className="glass rounded-2xl p-4">
                  <RecordingPlayer meetingId={meetingId} encryptedPath={encryptedPath} />
                </div>

                <button
                  type="button"
                  onClick={() => void flow.startDiarization()}
                  className="group relative w-full overflow-hidden rounded-xl bg-gradient-to-r from-indigo-500 via-violet-500 to-fuchsia-500 px-5 py-3 text-sm font-semibold text-white shadow-lg shadow-indigo-500/30 transition-all hover:shadow-xl active:scale-[0.99]"
                >
                  <span className="relative z-10 flex items-center justify-center gap-2">
                    <svg viewBox="0 0 24 24" fill="none" className="h-4 w-4" aria-hidden="true">
                      <path
                        d="M9.813 15.904L9 18.75l-.813-2.846a4.5 4.5 0 00-3.09-3.09L2.25 12l2.846-.813a4.5 4.5 0 003.09-3.09L9 5.25l.813 2.846a4.5 4.5 0 003.09 3.09L15.75 12l-2.846.813a4.5 4.5 0 00-3.09 3.09zM18.259 8.715L18 9.75l-.259-1.035a3.375 3.375 0 00-2.455-2.456L14.25 6l1.036-.259a3.375 3.375 0 002.455-2.456L18 2.25l.259 1.035a3.375 3.375 0 002.456 2.456L21.75 6l-1.035.259a3.375 3.375 0 00-2.456 2.456z"
                        stroke="currentColor"
                        strokeWidth="1.6"
                        strokeLinecap="round"
                        strokeLinejoin="round"
                      />
                    </svg>
                    Analyze meeting
                  </span>
                  <div className="absolute inset-0 bg-gradient-to-r from-white/0 via-white/10 to-white/0 opacity-0 transition-opacity group-hover:opacity-100" />
                </button>
              </div>
            )}
          </div>
        )}

        {/* Pipeline statuses */}
        {flow.status === 'processing' && <PipelineStatus label="Identifying speakers" />}
        {flow.status === 'summarizing' && <PipelineStatus label="Generating summary" />}

        {/* Speaker naming */}
        {flow.status === 'naming' && (
          <SpeakerNameModal
            speakers={flow.speakers}
            onAssignName={(id, name) => void flow.assignSpeakerName(id, name)}
            onGenerateSummary={(template) => void flow.startSummary(template)}
            generating={false}
          />
        )}

        {/* Summary */}
        {showSummary && flow.summary && flow.meetingId && flow.encryptedPath && (
          <div className="fade-up w-full overflow-y-auto">
            <SummaryView
              summary={flow.summary}
              meetingId={flow.meetingId}
              encryptedPath={flow.encryptedPath}
              onReset={() => {
                flow.reset();
                recording.start().catch(console.error);
              }}
            />
          </div>
        )}

        {flow.error && <p className="mt-4 text-center text-sm text-rose-300">{flow.error}</p>}
      </main>

      {showSettings && settings && (
        <SettingsModal
          initial={settings}
          saving={saving}
          onSave={(s) => {
            void save(s);
            setShowSettings(false);
          }}
          onClose={() => setShowSettings(false)}
        />
      )}
    </div>
  );
}

function PipelineStatus({ label }: { label: string }) {
  return (
    <div className="fade-up glass-strong flex flex-col items-center gap-4 rounded-2xl p-10">
      <div className="relative h-10 w-10">
        <span className="absolute inset-0 rounded-full bg-gradient-to-br from-indigo-400 to-fuchsia-500 opacity-30 blur-xl" />
        <span className="absolute inset-0 animate-spin rounded-full border-2 border-white/10 border-t-indigo-400" />
      </div>
      <div className="text-center">
        <p className="text-sm font-medium text-white/90">{label}…</p>
        <p className="mt-0.5 text-xs text-white/40">This may take a moment</p>
      </div>
    </div>
  );
}

function GatedApp() {
  const { settings, save } = useSettings();
  if (settings === null) return null;
  if (!settings.firstRunComplete) {
    return <FirstRunWizard initialSettings={settings} onComplete={(next) => void save(next)} />;
  }
  return <MainApp />;
}

export default function App() {
  if (isOverlay) {
    const meetingId = params.get('meeting_id');
    return <TranscriptOverlay meetingId={meetingId} />;
  }
  return <GatedApp />;
}
