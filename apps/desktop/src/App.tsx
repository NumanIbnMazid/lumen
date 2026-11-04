import { listen } from '@tauri-apps/api/event';
import { useEffect, useMemo, useState } from 'react';
import { BrowserRouter, Route, Routes } from 'react-router-dom';
import { AppBootShell } from './components/AppBootShell.js';
import { FirstRunWizard } from './components/FirstRunWizard.js';
import { LumenSourceLinks } from './components/LumenSourceLinks.js';
import { TranscriptOverlay } from './components/TranscriptOverlay.js';
import { useSettings } from './hooks/useSettings.js';
import { AccountProfilePage } from './pages/AccountProfilePage.js';
import { AutomationsPage } from './pages/Automations.js';
import { Home } from './pages/Home.js';
import { PersonalChat } from './pages/PersonalChat.js';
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
  const { settings, save, loadError, retryLoad } = useSettings();
  if (settings === null) return <AppBootShell error={loadError} onRetry={() => void retryLoad()} />;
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
      <LumenSourceLinks />
      <Routes>
        <Route path="/" element={<Main />}>
          <Route index element={<Home />} />
          {/* Five-surface IA (LUM-0034 phase C). New-IA aliases resolve to the
              existing pages; legacy paths are kept so deep links + the
              recording-stopped navigation keep working. */}
          <Route path="live" element={<Home />} />
          <Route path="chat" element={<PersonalChat />} />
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

/**
 * The captions overlay window, bound to a session that can change under it.
 *
 * LUM-0266: `open_overlay_window` used to close and rebuild this window on
 * every click, which raced its own teardown and failed. It now reuses an open
 * window and emits `overlay-set-meeting-id` to point it at another session —
 * a live window cannot be handed a new URL, so the meeting id has to arrive as
 * an event. Same arrangement as `pulse-set-meeting-id`.
 */
function OverlayWindow() {
  const initialMeetingId = useMemo(() => params.get('meeting_id'), []);
  const [meetingId, setMeetingId] = useState<string | null>(initialMeetingId);

  useEffect(() => {
    const subscription = listen<string>('overlay-set-meeting-id', (event) => {
      const next = event.payload;
      if (!next) return;
      setMeetingId((previous) => (previous === next ? previous : next));
    });
    return () => {
      void subscription.then((unlisten) => unlisten());
    };
  }, []);

  return <TranscriptOverlay meetingId={meetingId} />;
}

export default function App() {
  if (isOverlay) {
    return <OverlayWindow />;
  }
  if (isPulse) {
    return <Pulse />;
  }
  return <GatedAppBody />;
}
