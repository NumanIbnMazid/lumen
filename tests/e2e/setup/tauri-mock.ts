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

const BASE_SETTINGS = {
  configRevision: 1,
  theme: 'midnight',
  locale: 'en',
  firstRunComplete: true,
  autoStartRecording: false,
  speechmaticsApiKey: null,
  cloudSyncEnabled: false,
  recordSystemAudio: false,
  recordMicAudio: true,
  summaryAutoGenerate: false,
  summaryCustomTemplates: [],
  summaryTemplate: 'meeting',
  summaryOutputLanguage: 'en',
  summaryDetailLevel: 'standard',
  summaryExtraInstructions: '',
};

/** Default responses that let the app boot and render. */
const DEFAULT_RESPONSES: Record<string, unknown> = {
  get_settings: BASE_SETTINGS,
  get_settings_boot: BASE_SETTINGS,
  save_settings: BASE_SETTINGS,
  search_meetings: [],
  list_meetings: [],
  list_trashed_meetings: [],
  get_speakers: [],
  list_voice_library_profiles: [],
  list_audio_input_devices: [{ name: 'Built-in Microphone', isDefault: true }],
  is_recording_active: false,
  get_active_meeting_id: null,
  get_active_transcription_backend: null,
  get_recording_duration_ms: 0,
  get_audio_level: 0,
  get_app_version: '0.1.0',
  get_sync_status_summary: {
    status: 'disabled',
    authHealth: 'disabled',
    remoteHealth: 'disabled',
    queueHealth: 'ok',
    pendingChanges: 0,
    lastSyncedAtUnixMs: null,
    lastPushedAtUnixMs: null,
    lastPulledAtUnixMs: null,
    signedIn: false,
    userEmail: null,
    message: null,
    recentPushError: null,
    recentPushFailures: [],
    conflictCount: 0,
    cloudSyncPaused: false,
  },
  get_supabase_auth_status: { signedIn: false, supabaseUrlConfigured: false },
  list_unresolved_sync_conflicts: [],
  focus_main_window: null,
  resolve_profile_avatar_path: null,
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

  // SDK event system for @tauri-apps/api/event (plugin:event|listen path).
  // React 18 StrictMode double-invokes effect cleanups, which call _unlisten()
  // -> window.__TAURI_EVENT_PLUGIN_INTERNALS__.unregisterListener() — must exist.
  let nextEventId = 1;
  const sdkHandlers = {};

  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: function(event, id) {
      if (event && id != null && sdkHandlers[event]) delete sdkHandlers[event][id];
    },
  };

  window.__TAURI_INTERNALS__ = {
    transformCallback: function (callback) {
      return callback;
    },
    invoke: async function (cmd, args) {
      // Tauri event plugin — must return numeric IDs.
      if (cmd === 'plugin:event|listen') {
        const id = nextEventId++;
        const evName = args && args.event;
        const handler = args && args.handler;
        if (evName && typeof handler === 'function') {
          sdkHandlers[evName] = sdkHandlers[evName] || {};
          sdkHandlers[evName][id] = handler;
        }
        return id;
      }
      if (cmd === 'plugin:event|unlisten') {
        const id = args && args.eventId;
        const evName = args && args.event;
        if (evName && id != null && sdkHandlers[evName]) delete sdkHandlers[evName][id];
        return null;
      }
      if (Object.prototype.hasOwnProperty.call(RESPONSES, cmd)) {
        return RESPONSES[cmd];
      }
      console.debug('[tauri-mock] unhandled invoke:', cmd, args);
      return null;
    },
    metadata: { version: '2.0.0' },
  };

  // Minimal legacy listen/emit (kept for direct __TAURI_INTERNALS__.listen callers).
  window.__TAURI_INTERNALS__.listen = async function (event, handler) {
    listeners[event] = listeners[event] || [];
    listeners[event].push(handler);
    return function () {
      listeners[event] = (listeners[event] || []).filter(function (h) { return h !== handler; });
    };
  };

  window.__TAURI_INTERNALS__.emit = async function (event, payload) {
    (listeners[event] || []).forEach(function (h) { h({ event, payload }); });
    // Also fire SDK listeners.
    const sdkEvt = sdkHandlers[event] || {};
    Object.values(sdkEvt).forEach(function(fn) {
      try { if (typeof fn === 'function') fn({ event, payload }); } catch {}
    });
  };

  // Alias the old v1-style global so any stale code still works.
  window.__TAURI__ = window.__TAURI_INTERNALS__;
})();
`;
}

export async function injectTauriMock(page: Page, overrides: MockOverrides = {}): Promise<void> {
  await page.addInitScript({ content: buildMockScript(overrides) });
}
