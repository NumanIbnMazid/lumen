import { useState } from 'react';
import { RecordingControls } from './components/RecordingControls.js';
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

  return (
    <main className="relative flex min-h-screen flex-col items-center justify-center bg-neutral-900">
      <button
        type="button"
        onClick={() => setShowSettings(true)}
        className="absolute right-4 top-4 rounded px-3 py-1 text-xs text-white/40 hover:text-white/80"
      >
        Settings
      </button>

      <h1 className="mb-2 text-2xl font-bold tracking-tight text-white/80">Lumen</h1>

      {/* Recording phase */}
      {!showPipeline && (
        <>
          <RecordingControls />
          {isStopped && encryptedPath && (
            <button
              type="button"
              onClick={() => void flow.startDiarization()}
              className="mt-4 rounded-full bg-indigo-600 px-6 py-2.5 text-sm font-semibold text-white hover:bg-indigo-500"
            >
              Analyze Meeting
            </button>
          )}
        </>
      )}

      {/* Processing spinner */}
      {flow.status === 'processing' && (
        <div className="flex flex-col items-center gap-3 text-white/60">
          <span className="text-sm">Identifying speakers…</span>
          <span className="h-6 w-6 animate-spin rounded-full border-2 border-white/20 border-t-white/70" />
        </div>
      )}

      {/* Summarizing spinner */}
      {flow.status === 'summarizing' && (
        <div className="flex flex-col items-center gap-3 text-white/60">
          <span className="text-sm">Generating summary…</span>
          <span className="h-6 w-6 animate-spin rounded-full border-2 border-white/20 border-t-white/70" />
        </div>
      )}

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
      {flow.status === 'done' && flow.summary && flow.meetingId && flow.encryptedPath && (
        <SummaryView
          summary={flow.summary}
          meetingId={flow.meetingId}
          encryptedPath={flow.encryptedPath}
          onReset={() => {
            flow.reset();
            recording.start().catch(console.error);
          }}
        />
      )}

      {flow.error && <p className="mt-4 text-sm text-rose-400">{flow.error}</p>}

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
    </main>
  );
}

export default function App() {
  if (isOverlay) {
    const meetingId = params.get('meeting_id');
    return <TranscriptOverlay meetingId={meetingId} />;
  }
  return <MainApp />;
}
