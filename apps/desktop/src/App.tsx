import { useState } from 'react';
import { FirstRunWizard } from './components/FirstRunWizard.js';
import { LiveTranscript } from './components/LiveTranscript.js';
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

function MainApp() {
  const { status, meetingId, encryptedPath, ...recording } = useRecording();
  const { settings, saving, save } = useSettings();
  const [showSettings, setShowSettings] = useState(false);

  const flow = useMeetingFlow(
    status === 'stopped' ? meetingId : null,
    status === 'stopped' ? encryptedPath : null
  );

  const isStopped = status === 'stopped';
  const showPipeline = isStopped && flow.status !== 'idle';
  const showSummary =
    flow.status === 'done' && flow.summary && flow.meetingId && flow.encryptedPath;

  return (
    <div className="app-bg flex min-h-screen flex-col text-white/90">
      {/* ─── Header ──────────────────────────────────────────────────── */}
      <header className="relative z-10 flex items-center justify-between px-6 py-5 sm:px-10">
        <div className="flex items-center gap-3">
          <div className="flex h-8 w-8 items-center justify-center rounded-xl bg-gradient-to-br from-indigo-400 to-fuchsia-500 shadow-lg shadow-indigo-500/30">
            <svg viewBox="0 0 24 24" fill="none" className="h-4 w-4 text-white" aria-hidden="true">
              <path
                d="M12 3v2m0 14v2m9-9h-2M5 12H3m15.364-6.364l-1.414 1.414M6.05 17.95l-1.414 1.414m0-13.728l1.414 1.414m11.314 11.314l1.414 1.414"
                stroke="currentColor"
                strokeWidth="2"
                strokeLinecap="round"
              />
            </svg>
          </div>
          <div className="flex flex-col leading-none">
            <span className="text-base font-semibold tracking-tight">Lumen</span>
            <span className="text-[10px] font-medium uppercase tracking-[0.2em] text-white/40">
              AI Meeting Companion
            </span>
          </div>
        </div>

        <button
          type="button"
          onClick={() => setShowSettings(true)}
          className="glass rounded-full px-4 py-2 text-xs font-medium text-white/70 transition-colors hover:bg-white/[0.08] hover:text-white"
        >
          Settings
        </button>
      </header>

      {/* ─── Main ────────────────────────────────────────────────────── */}
      <main className="relative z-10 flex flex-1 flex-col items-center justify-center px-4 pb-12 sm:px-8">
        <div className="w-full max-w-2xl">
          {/* Recording phase — main glass card */}
          {!showPipeline && !showSummary && (
            <div className="fade-up">
              {!isStopped && (
                <div className="mb-6 text-center">
                  <h1 className="bg-gradient-to-br from-white via-white to-white/60 bg-clip-text text-4xl font-semibold tracking-tight text-transparent sm:text-5xl">
                    Capture every meeting.
                  </h1>
                  <p className="mt-3 text-sm text-white/50 sm:text-base">
                    Records, transcribes, and summarizes — entirely on your machine.
                  </p>
                </div>
              )}

              <div className="glass rounded-3xl p-8 sm:p-10">
                <RecordingControls />
              </div>

              {/* Live transcript — visible during active recording */}
              {(status === 'recording' || status === 'paused') && meetingId && (
                <div className="fade-up mt-6">
                  <LiveTranscript meetingId={meetingId} />
                </div>
              )}

              {/* After stop: player + analyze CTA */}
              {isStopped && encryptedPath && meetingId && (
                <div className="fade-up mt-6 space-y-4">
                  <div className="glass rounded-3xl p-6 sm:p-8">
                    <RecordingPlayer meetingId={meetingId} encryptedPath={encryptedPath} />
                  </div>

                  <button
                    type="button"
                    onClick={() => void flow.startDiarization()}
                    className="group relative w-full overflow-hidden rounded-2xl bg-gradient-to-r from-indigo-500 via-violet-500 to-fuchsia-500 px-6 py-4 text-sm font-semibold text-white shadow-lg shadow-indigo-500/30 transition-all hover:shadow-xl hover:shadow-indigo-500/40 active:scale-[0.99]"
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
            <div className="fade-up">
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
        </div>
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
    <div className="fade-up glass-strong flex flex-col items-center gap-5 rounded-3xl p-12">
      <div className="relative h-12 w-12">
        <span className="absolute inset-0 rounded-full bg-gradient-to-br from-indigo-400 to-fuchsia-500 opacity-30 blur-xl" />
        <span className="absolute inset-0 animate-spin rounded-full border-2 border-white/10 border-t-indigo-400" />
      </div>
      <div className="text-center">
        <p className="text-base font-medium text-white/90">{label}…</p>
        <p className="mt-1 text-xs text-white/40">This may take a moment</p>
      </div>
    </div>
  );
}

/** First-run gate. Lives in its own component so MainApp's hook order
 *  isn't disturbed by an early return — Rules of Hooks. */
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
