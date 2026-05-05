import { RecordingControls } from './components/RecordingControls.js';

export default function App() {
  return (
    <main className="flex min-h-screen flex-col items-center justify-center bg-neutral-900">
      <h1 className="mb-2 text-2xl font-bold tracking-tight text-white/80">Lumen</h1>
      <RecordingControls />
    </main>
  );
}
