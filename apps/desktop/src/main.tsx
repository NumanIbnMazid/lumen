import { invoke } from '@tauri-apps/api/core';
import React from 'react';
import ReactDOM from 'react-dom/client';
import App from './App';
import { ThemeProvider } from './components/ThemeProvider.js';
import type { Settings } from './hooks/useSettings.js';
import type { ThemeKey } from './hooks/useTheme.js';
import './index.css';

const isPulse = new URLSearchParams(window.location.search).has('pulse');
if (isPulse) {
  document.body.classList.add('pulse-window');
}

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
      <ThemeProvider initialTheme={initialTheme}>
        <App />
      </ThemeProvider>
    </React.StrictMode>
  );
}

bootstrap().catch(console.error);
