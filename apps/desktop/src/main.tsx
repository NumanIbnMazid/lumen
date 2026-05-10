import { invoke } from '@tauri-apps/api/core';
import React from 'react';
import ReactDOM from 'react-dom/client';
import App from './App';
import { AppErrorBoundary } from './components/AppErrorBoundary.js';
import { ThemeProvider } from './components/ThemeProvider.js';
import type { Settings } from './hooks/useSettings.js';
import type { ThemeKey } from './hooks/useTheme.js';
import { installGlobalErrorHandlers } from './lib/globalErrorHandlers.js';
import './index.css';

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

async function bootstrap() {
  let initialTheme: ThemeKey = 'system';
  try {
    const settings = await invoke<Settings>('get_settings');
    initialTheme = (settings.theme as ThemeKey) || 'system';
  } catch {
    // use default
  }

  const rootEl = document.getElementById('root');
  if (!rootEl) throw new Error('#root element not found');

  ReactDOM.createRoot(rootEl).render(
    <React.StrictMode>
      <AppErrorBoundary>
        <ThemeProvider initialTheme={initialTheme}>
          <App />
        </ThemeProvider>
      </AppErrorBoundary>
    </React.StrictMode>
  );
}

bootstrap().catch(console.error);
