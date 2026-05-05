import { RecordingControls } from './components/RecordingControls.js';
import { TranscriptOverlay } from './components/TranscriptOverlay.js';

const isOverlay = new URLSearchParams(window.location.search).has('overlay');

export default function App() {
  if (isOverlay) {
    // This window is opened by Tauri when recording starts.
    // It receives the meeting_id from the URL search param.
    const meetingId = new URLSearchParams(window.location.search).get('meeting_id');
    return <TranscriptOverlay meetingId={meetingId} />;
  }

  return (
    <main className="flex min-h-screen flex-col items-center justify-center bg-neutral-900">
      <h1 className="mb-2 text-2xl font-bold tracking-tight text-white/80">Lumen</h1>
      <RecordingControls />
    </main>
  );
}
