import { BrowserRouter, Route, Routes } from 'react-router-dom';
import { AppBootShell } from './components/AppBootShell.js';
import { FirstRunWizard } from './components/FirstRunWizard.js';
import { TranscriptOverlay } from './components/TranscriptOverlay.js';
import { useSettings } from './hooks/useSettings.js';
import { AccountProfilePage } from './pages/AccountProfilePage.js';
import { AutomationsPage } from './pages/Automations.js';
import { Home } from './pages/Home.js';
import { SessionDetail } from './pages/SessionDetail.js';
import { SessionsList } from './pages/SessionsList.js';
import { SettingsPage } from './pages/Settings.js';
import { SignInPage } from './pages/SignInPage.js';
import { TrashList } from './pages/TrashList.js';
import { VoicesLibraryPage } from './pages/VoicesLibrary.js';
import { Main } from './windows/Main.js';
import { Pulse } from './windows/Pulse.js';

const params = new URLSearchParams(window.location.search);
const isOverlay = params.has('overlay');
const isPulse = params.has('pulse');

function GatedAppBody() {
  const { settings, save } = useSettings();
  if (settings === null) return <AppBootShell />;
  if (!settings.firstRunComplete) {
    return (
      <FirstRunWizard
        initialSettings={settings}
        onComplete={(next) => void save(next)}
        onSignIn={async (next) => {
          await save(next);
          window.history.replaceState(null, '', '/sign-in');
        }}
      />
    );
  }
  return (
    <BrowserRouter>
      <Routes>
        <Route path="/" element={<Main />}>
          <Route index element={<Home />} />
          {/* Five-surface IA (LUM-0034 phase C). New-IA aliases resolve to the
              existing pages; legacy paths are kept so deep links + the
              recording-stopped navigation keep working. */}
          <Route path="live" element={<Home />} />
          <Route path="meetings" element={<SessionsList />} />
          <Route path="speakers" element={<VoicesLibraryPage />} />
          <Route path="automations" element={<AutomationsPage />} />
          <Route path="sessions" element={<SessionsList />} />
          <Route path="trash" element={<TrashList />} />
          <Route path="sessions/:id" element={<SessionDetail />} />
          <Route path="sessions/:id/playback" element={<SessionDetail />} />
          <Route path="sessions/:id/video-playback" element={<SessionDetail />} />
          <Route path="sessions/:id/echo" element={<SessionDetail />} />
          <Route path="sessions/:id/margins" element={<SessionDetail />} />
          <Route path="voices-library" element={<VoicesLibraryPage />} />
          <Route path="sign-in" element={<SignInPage />} />
          <Route path="account" element={<AccountProfilePage />} />
          <Route path="settings" element={<SettingsPage />} />
        </Route>
      </Routes>
    </BrowserRouter>
  );
}

export default function App() {
  if (isOverlay) {
    const meetingId = params.get('meeting_id');
    return <TranscriptOverlay meetingId={meetingId} />;
  }
  if (isPulse) {
    return <Pulse />;
  }
  return <GatedAppBody />;
}
