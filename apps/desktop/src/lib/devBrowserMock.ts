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
  // Anything that yields a collection → empty; anything else → null. Pages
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
