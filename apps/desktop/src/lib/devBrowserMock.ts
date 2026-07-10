/**
 * Dev-only Tauri bridge stub so the desktop frontend renders in a plain
 * browser (`vite` / `vite preview`) for **design QA** — no full `tauri dev`
 * build required. This makes the appearance/layout work previewable and
 * screenshot-able without native tooling.
 *
 * Hard guardrails — this can never touch the real app or a production build:
 *   1. `import.meta.env.DEV` — the whole module body is dropped from prod
 *      bundles by the bundler's dead-code elimination.
 *   2. It installs ONLY when `window.__TAURI_INTERNALS__` is absent, which is
 *      true exclusively in a plain browser. Inside the actual Tauri webview
 *      the real bridge already exists, so this no-ops.
 *
 * It is intentionally shallow: settings commands return defaults (so the app
 * boots past its settings gate), list/get commands return empty, and events
 * are inert. Pages render their empty/first states — enough to evaluate
 * chrome, theme, glass material, spacing, and typography. It is NOT a
 * data fixture; never use it to reason about real content.
 */

type TauriInternals = {
  invoke: (cmd: string, args?: unknown) => Promise<unknown>;
  transformCallback: (cb: (payload: unknown) => void, once?: boolean) => number;
  metadata?: unknown;
};

declare global {
  interface Window {
    __TAURI_INTERNALS__?: TauriInternals;
  }
}

/** Minimal settings; `normalizeSettingsInbound` fills every other field. */
const MOCK_SETTINGS = {
  firstRunComplete: true,
  theme: 'midnight',
  glassLevel: 'standard',
  panelTransparency: 50,
  accent: 'iris',
};

// A tiny fixture so the design-QA harness shows POPULATED states (meeting rows,
// participant avatars, speaker strips) — not only empty states. Not real data.
const DAY = 86_400_000;
const BASE = 1_760_000_000_000; // fixed epoch so renders are deterministic
const MOCK_SESSIONS = [
  {
    id: 'mock-1',
    title: 'Weekly product sync',
    status: 'complete',
    createdAt: BASE,
    startedAt: BASE,
    endedAt: BASE + 1_920_000,
    durationMs: 1_920_000,
    segmentCount: 214,
    speakerCount: 4,
    declaredLanguage: 'en',
    detectedLanguage: 'en',
  },
  {
    id: 'mock-2',
    title: 'Design review — Liquid Glass',
    status: 'complete',
    createdAt: BASE - DAY,
    startedAt: BASE - DAY,
    endedAt: BASE - DAY + 2_640_000,
    durationMs: 2_640_000,
    segmentCount: 302,
    speakerCount: 3,
    declaredLanguage: 'en',
    detectedLanguage: 'en',
  },
  {
    id: 'mock-3',
    title: 'Customer call — Acme',
    status: 'interrupted',
    createdAt: BASE - 5 * DAY,
    startedAt: BASE - 5 * DAY,
    endedAt: BASE - 5 * DAY + 1_080_000,
    durationMs: 1_080_000,
    segmentCount: 96,
    speakerCount: 2,
    declaredLanguage: 'auto',
    detectedLanguage: 'es',
  },
];
const MOCK_SPEAKERS = [
  { id: 'sp-1', meeting_id: 'mock-1', label: 'S1', name: 'Rashid Khan', match_source: 'manual' },
  { id: 'sp-2', meeting_id: 'mock-1', label: 'S2', name: 'Ada Lovelace', match_source: 'auto' },
  { id: 'sp-3', meeting_id: 'mock-1', label: 'S3', name: null, match_source: 'unknown' },
  { id: 'sp-4', meeting_id: 'mock-1', label: 'S4', name: 'Kai', match_source: 'auto' },
];

function mockInvoke(cmd: string): Promise<unknown> {
  // Event plugin: listen must resolve to a handler id; the rest are inert.
  if (cmd === 'plugin:event|listen') return Promise.resolve(0);
  if (cmd.startsWith('plugin:event|')) return Promise.resolve(null);

  if (cmd === 'get_settings' || cmd === 'get_settings_boot' || cmd === 'save_settings') {
    return Promise.resolve(MOCK_SETTINGS);
  }
  // Configured-but-signed-out so the sign-in form (not the "not configured"
  // fallback) renders for design QA.
  if (cmd === 'get_supabase_auth_status') {
    return Promise.resolve({
      signedIn: false,
      userId: null,
      userEmail: null,
      supabaseUrlConfigured: true,
    });
  }
  // Sample fixtures so populated states (meeting rows, participant avatars,
  // speaker strips) are visible for design QA.
  if (cmd === 'search_meetings') return Promise.resolve(MOCK_SESSIONS);
  if (cmd === 'get_meeting') return Promise.resolve(MOCK_SESSIONS[0]);
  if (cmd === 'speakers_list') return Promise.resolve(MOCK_SPEAKERS);

  // Anything else that yields a collection → empty; scalars → null. Pages
  // then render their empty states rather than crashing on undefined.
  if (/^(list_|get_.*(s|list)$)|sessions|meetings|voices|profiles|templates/.test(cmd)) {
    return Promise.resolve([]);
  }
  return Promise.resolve(null);
}

let counter = 0;

/** Install the stub if (and only if) we are in a dev browser without Tauri. */
export function installDevBrowserMock(): void {
  if (!import.meta.env.DEV) return;
  if (typeof window === 'undefined') return;
  if (window.__TAURI_INTERNALS__) return; // real Tauri webview — never override

  window.__TAURI_INTERNALS__ = {
    invoke: (cmd) => mockInvoke(cmd),
    transformCallback: () => {
      counter += 1;
      return counter;
    },
    metadata: {
      currentWindow: { label: 'main' },
      currentWebview: { label: 'main' },
    },
  };
  console.info('[lumen] dev browser mock installed (no Tauri bridge) — design-QA mode');
}
