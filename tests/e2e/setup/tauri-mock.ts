/**
 * Injects a lightweight `window.__TAURI_INTERNALS__` stub so Tauri API calls
 * (`invoke`, `listen`, `emit`) resolve with controllable mock data rather than
 * crashing when the React app is running under the Vite dev server (no Tauri
 * WebView runtime).
 *
 * Usage in a Playwright spec:
 *
 *   import { injectTauriMock } from '../setup/tauri-mock';
 *   test.beforeEach(({ page }) => injectTauriMock(page));
 *
 * To customise a response for one test, call `injectTauriMock(page, { overrides })`
 * where `overrides` is a map of `command → return_value`.
 */

import type { Page } from '@playwright/test';

export interface MockOverrides {
  [command: string]: unknown;
}

/** Default responses that let the app boot and render. */
const DEFAULT_RESPONSES: Record<string, unknown> = {
  get_settings: {
    theme: 'midnight',
    locale: 'en',
    firstRunComplete: true,
    autoStartRecording: false,
    speechmaticsApiKey: null,
    cloudSyncEnabled: false,
    recordSystemAudio: false,
    recordMicAudio: true,
    summaryAutoGenerate: false,
  },
  get_meetings: [],
  get_trash_meetings: [],
  get_speakers: [],
  is_recording_active: false,
  get_active_meeting_id: null,
  get_active_transcription_backend: null,
  get_app_version: '0.1.0',
  get_sync_status: { state: 'idle', pendingItems: 0 },
  get_cloud_sync_conflicts: [],
};

/**
 * Returns the inline script string that sets up `window.__TAURI_INTERNALS__`.
 * Playwright's `addInitScript` runs this before any app code.
 */
function buildMockScript(overrides: MockOverrides): string {
  const responses = { ...DEFAULT_RESPONSES, ...overrides };

  return `
(function () {
  const RESPONSES = ${JSON.stringify(responses)};
  const listeners = {};

  window.__TAURI_INTERNALS__ = {
    transformCallback: function (callback, once) {
      return callback;
    },
    invoke: async function (cmd, _args) {
      if (Object.prototype.hasOwnProperty.call(RESPONSES, cmd)) {
        return RESPONSES[cmd];
      }
      console.debug('[tauri-mock] unhandled invoke:', cmd, _args);
      return null;
    },
    metadata: { version: '2.0.0' },
  };

  // Minimal event system so listen() / emit() don't throw.
  window.__TAURI_INTERNALS__.listen = async function (event, handler) {
    listeners[event] = listeners[event] || [];
    listeners[event].push(handler);
    return function () {
      listeners[event] = (listeners[event] || []).filter(function (h) { return h !== handler; });
    };
  };

  window.__TAURI_INTERNALS__.emit = async function (event, payload) {
    (listeners[event] || []).forEach(function (h) { h({ event, payload }); });
  };

  // Alias the old v1-style global so any stale code still works.
  window.__TAURI__ = window.__TAURI_INTERNALS__;
})();
`;
}

export async function injectTauriMock(page: Page, overrides: MockOverrides = {}): Promise<void> {
  await page.addInitScript({ content: buildMockScript(overrides) });
}
