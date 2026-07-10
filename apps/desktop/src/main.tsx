import React from 'react';
import ReactDOM from 'react-dom/client';
import App from './App';
import { AppErrorBoundary } from './components/AppErrorBoundary.js';
import { ThemeProvider } from './components/ThemeProvider.js';
import { SettingsProvider } from './hooks/useSettings.js';
import { installDevBrowserMock } from './lib/devBrowserMock.js';
import { installGlobalErrorHandlers } from './lib/globalErrorHandlers.js';
import './index.css';

// Dev-only: when running in a plain browser (no Tauri bridge), stub the IPC so
// the UI renders for design QA. No-ops in the real app and in prod builds.
installDevBrowserMock();

const isPulse = new URLSearchParams(window.location.search).has('pulse');
if (isPulse) {
  document.body.classList.add('pulse-window');
}

function installDesktopGuards() {
  // Keep the app feeling native: disable default browser context menu.
  window.addEventListener('contextmenu', (e) => {
    e.preventDefault();
  });

  // Prevent common webview devtools shortcuts.
  window.addEventListener('keydown', (e) => {
    const key = e.key.toLowerCase();
    const isMac = navigator.platform.toLowerCase().includes('mac');
    const blockF12 = key === 'f12';
    const blockCtrlShift =
      !isMac && e.ctrlKey && e.shiftKey && (key === 'i' || key === 'j' || key === 'c');
    const blockCmdAlt =
      isMac && e.metaKey && e.altKey && (key === 'i' || key === 'j' || key === 'c');
    if (blockF12 || blockCtrlShift || blockCmdAlt) {
      e.preventDefault();
      e.stopPropagation();
    }
  });
}

installDesktopGuards();
installGlobalErrorHandlers();

function bootstrap() {
  const rootEl = document.getElementById('root');
  if (!rootEl) throw new Error('#root element not found');

  const removeBootLoader = () => {
    document.getElementById('boot-loader')?.remove();
  };

  // Mount React synchronously. `public/theme-boot.js` already seeds
  // `<html data-theme="…">` from the OS preference before this bundle even
  // runs, and `ThemeProvider` listens for `settings-changed` so any persisted
  // theme override re-applies at runtime. Doing an `await invoke('get_settings')`
  // here used to block first paint of every webview, including Pulse — on
  // Windows that compounded with the heartbeat + transcription startup and
  // left the new Pulse webview stuck on a white, unresponsive shell.
  ReactDOM.createRoot(rootEl).render(
    <React.StrictMode>
      <AppErrorBoundary>
        <ThemeProvider initialTheme="system">
          <SettingsProvider>
            <App />
          </SettingsProvider>
        </ThemeProvider>
      </AppErrorBoundary>
    </React.StrictMode>
  );
  removeBootLoader();
}

bootstrap();
