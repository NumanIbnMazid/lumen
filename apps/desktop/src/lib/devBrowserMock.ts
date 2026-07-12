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

// In-session mutable settings so design-QA can actually EXERCISE settings-mutating
// surfaces (Automations auto-transcribe toggle, Appearance theme/accent/glass/
// transparency, recap defaults): `save_settings` echoes the saved payload and later
// `get_settings` reflects it, instead of every change reverting to the fixture. Resets
// on reload (no real persistence) — that's fine for QA.
let currentSettings: Record<string, unknown> = { ...MOCK_SETTINGS };

// A tiny fixture so the design-QA harness shows POPULATED states (meeting rows,
// participant avatars, speaker strips) — not only empty states. Not real data.
const DAY = 86_400_000;
const BASE = 1_760_000_000_000; // fixed epoch so renders are deterministic
const MOCK_SESSIONS = [
  {
    id: 'mock-1',
    title: 'Weekly product sync',
    status: 'done',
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
    status: 'done',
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
// Cross-session voice-library profiles so the Speaker Studio renders populated
// (profile rows, stats, avatars) for design QA. Names match MOCK_SPEAKERS.
const MOCK_VOICE_PROFILES = [
  {
    id: 'vp-1',
    name: 'Rashid Khan',
    sessionsAttended: 3,
    totalSegments: 214,
    totalSpeakingMs: 640_000,
    firstSeenAt: BASE - 30 * DAY,
    lastSeenAt: BASE,
  },
  {
    id: 'vp-2',
    name: 'Ada Lovelace',
    sessionsAttended: 2,
    totalSegments: 156,
    totalSpeakingMs: 420_000,
    firstSeenAt: BASE - 20 * DAY,
    lastSeenAt: BASE - DAY,
  },
  {
    id: 'vp-3',
    name: 'Kai',
    sessionsAttended: 1,
    totalSegments: 63,
    totalSpeakingMs: 180_000,
    firstSeenAt: BASE - 5 * DAY,
    lastSeenAt: BASE - 5 * DAY,
  },
];
const MOCK_SPEAKERS = [
  { id: 'sp-1', meeting_id: 'mock-1', label: 'S1', name: 'Rashid Khan', match_source: 'manual' },
  { id: 'sp-2', meeting_id: 'mock-1', label: 'S2', name: 'Ada Lovelace', match_source: 'auto' },
  { id: 'sp-3', meeting_id: 'mock-1', label: 'S3', name: null, match_source: 'unknown' },
  { id: 'sp-4', meeting_id: 'mock-1', label: 'S4', name: 'Kai', match_source: 'auto' },
];

// A short diarized conversation so the transcript surface renders populated for
// design QA (speaker turns, colour rails, an unnamed "Speaker N"). Wire format
// is snake_case; speaker_id links to MOCK_SPEAKERS. Not real data.
//
// Authored as PLAIN object literals (not `[...].map(...)`): a top-level `.map`
// call reads as a side effect to the minifier, which then can't tree-shake it,
// so the fixture text leaked into the production bundle. Pure data literals are
// dropped by dead-code elimination like MOCK_SESSIONS/MOCK_SPEAKERS above.
const MOCK_TRANSCRIPT = [
  {
    id: 'seg-1',
    meeting_id: 'mock-1',
    start_ms: 0,
    end_ms: 4200,
    language: 'en',
    speaker_id: 'sp-1',
    created_at: BASE,
    text: "Alright, thanks everyone for joining the weekly sync. Let's start with the release.",
  },
  {
    id: 'seg-2',
    meeting_id: 'mock-1',
    start_ms: 4500,
    end_ms: 9000,
    language: 'en',
    speaker_id: 'sp-2',
    created_at: BASE + 4500,
    text: 'The Liquid Glass appearance work landed — themes, glass levels, and the transparency slider are all shipping.',
  },
  {
    id: 'seg-3',
    meeting_id: 'mock-1',
    start_ms: 9200,
    end_ms: 13000,
    language: 'en',
    speaker_id: 'sp-4',
    created_at: BASE + 9200,
    text: 'Nice. Did we get the contrast issues on the light theme sorted?',
  },
  {
    id: 'seg-4',
    meeting_id: 'mock-1',
    start_ms: 13200,
    end_ms: 18000,
    language: 'en',
    speaker_id: 'sp-2',
    created_at: BASE + 13200,
    text: 'Yes — daybreak muted text now clears the WCAG floor. I re-checked all four themes.',
  },
  {
    id: 'seg-5',
    meeting_id: 'mock-1',
    start_ms: 18200,
    end_ms: 22000,
    language: 'en',
    speaker_id: 'sp-1',
    created_at: BASE + 18200,
    text: 'Great. And where are we on diarization accuracy?',
  },
  {
    id: 'seg-6',
    meeting_id: 'mock-1',
    start_ms: 22200,
    end_ms: 28000,
    language: 'en',
    speaker_id: 'sp-3',
    created_at: BASE + 22200,
    text: "We're at 0.86 to 1.0 DER on the benchmark set offline. Segmentation was the biggest lever.",
  },
  {
    id: 'seg-7',
    meeting_id: 'mock-1',
    start_ms: 28200,
    end_ms: 33000,
    language: 'en',
    speaker_id: 'sp-4',
    created_at: BASE + 28200,
    text: 'The speaker avatars on the meetings list look really sharp, by the way.',
  },
  {
    id: 'seg-8',
    meeting_id: 'mock-1',
    start_ms: 33200,
    end_ms: 38000,
    language: 'en',
    speaker_id: 'sp-1',
    created_at: BASE + 33200,
    text: "Agreed. Let's make sure the overview bar ships alongside it. Anything blocking?",
  },
  {
    id: 'seg-9',
    meeting_id: 'mock-1',
    start_ms: 38200,
    end_ms: 43000,
    language: 'en',
    speaker_id: 'sp-2',
    created_at: BASE + 38200,
    text: "Just the transcript tab polish — I'll pick that up this week.",
  },
  {
    id: 'seg-10',
    meeting_id: 'mock-1',
    start_ms: 43200,
    end_ms: 47000,
    language: 'en',
    speaker_id: 'sp-1',
    created_at: BASE + 43200,
    text: "Perfect. Let's wrap there. Thanks, all.",
  },
];

// A recap fixture so the Recap tab renders populated (sections, action items,
// key timestamps) for design QA instead of the empty "no recap yet" state. Shape
// matches SummaryPayload; not real content.
const MOCK_SUMMARY = {
  id: 'sum-1',
  meetingId: 'mock-1',
  title: 'Weekly product sync — recap',
  template: 'meeting',
  outputLanguage: 'en',
  detailLevel: 'standard',
  provider: 'assemblyai_llm_gateway',
  fallbackNotice: null,
  createdAt: BASE + 47_000,
  sections: [
    {
      id: 'sec-1',
      title: 'Decisions',
      content:
        '- Liquid Glass appearance work ships this release (themes, glass levels, transparency slider).\n- Daybreak muted text now clears the WCAG AA floor across all four themes.',
      speakers: ['Ada Lovelace'],
      anchorTimeS: 4,
      endTimeS: 18,
      transcriptContext: null,
      originalContent: null,
      manuallyEditedAt: null,
    },
    {
      id: 'sec-2',
      title: 'Diarization accuracy',
      content:
        'Offline DER is 0.86–1.00 on the benchmark set; segmentation was the single biggest lever.',
      speakers: [],
      anchorTimeS: 22,
      endTimeS: 28,
      transcriptContext: null,
      originalContent: null,
      manuallyEditedAt: null,
    },
  ],
  actionItems: [
    'Ship the session overview bar alongside the participant avatars.',
    'Polish the transcript tab this week.',
  ],
  keyTimestamps: [
    { label: 'Release status', timeS: 4 },
    { label: 'Diarization accuracy', timeS: 22 },
  ],
};

function mockInvoke(cmd: string, args?: unknown): Promise<unknown> {
  // Event plugin: listen must resolve to a handler id; the rest are inert.
  if (cmd === 'plugin:event|listen') return Promise.resolve(0);
  if (cmd.startsWith('plugin:event|')) return Promise.resolve(null);

  if (cmd === 'get_settings' || cmd === 'get_settings_boot') {
    return Promise.resolve(currentSettings);
  }
  if (cmd === 'save_settings') {
    // The real command persists + returns the saved settings; mirror that so the UI
    // reflects the change (see `currentSettings`). `useSettings` calls it as
    // `save_settings({ settings })`.
    const saved = (args as { settings?: Record<string, unknown> } | undefined)?.settings;
    if (saved) currentSettings = { ...MOCK_SETTINGS, ...saved };
    return Promise.resolve(currentSettings);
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
  if (cmd === 'search_meetings') {
    // Filter the fixtures so the search box + date range actually narrow results
    // in-browser (design QA). Title-substring only — a simplification of the real
    // FTS search, which also matches transcript/summary/speaker text.
    const a = (args ?? {}) as {
      query?: string | null;
      from_ms?: number | null;
      to_ms?: number | null;
    };
    const q = (a.query ?? '').trim().toLowerCase();
    const rows = MOCK_SESSIONS.filter((s) => {
      if (q && !s.title.toLowerCase().includes(q)) return false;
      if (a.from_ms != null && s.createdAt < a.from_ms) return false;
      if (a.to_ms != null && s.createdAt > a.to_ms) return false;
      return true;
    });
    return Promise.resolve(rows);
  }
  if (cmd === 'get_meeting') return Promise.resolve(MOCK_SESSIONS[0]);
  // Recap fixture so the Recap tab renders populated (not the empty state).
  if (cmd === 'get_summary') return Promise.resolve(MOCK_SUMMARY);
  if (cmd === 'speakers_list') return Promise.resolve(MOCK_SPEAKERS);
  // Voice-library profiles so the Speaker Studio list renders populated.
  if (cmd === 'list_voice_library_profiles') return Promise.resolve(MOCK_VOICE_PROFILES);
  // Full transcript for design QA; the incremental "since" poll has nothing new.
  if (cmd === 'get_transcript_segments') return Promise.resolve(MOCK_TRANSCRIPT);
  if (cmd === 'get_transcript_segments_since') return Promise.resolve([]);
  // Acoustic diagnostics: idle in the browser (no live recording).
  if (cmd === 'get_acoustic_diagnostics') return Promise.resolve(null);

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
    invoke: (cmd, args) => mockInvoke(cmd, args),
    transformCallback: () => {
      counter += 1;
      return counter;
    },
    metadata: {
      currentWindow: { label: 'main' },
      currentWebview: { label: 'main' },
    },
  };

  // The event plugin's `unlisten()` calls `window.__TAURI_EVENT_PLUGIN_INTERNALS__
  // .unregisterListener(...)` directly (not via `invoke`). Without this shim, every
  // `listen()` cleanup — which React 18 StrictMode fires on its dev mount→unmount→
  // remount cycle (useSpeakers, useVoiceLibrary, …) — throws
  // "Cannot read properties of undefined (reading 'unregisterListener')", surfacing
  // the global "Something went wrong" modal on cold boot in the design-QA browser.
  // No-op here: the mock has no real event bus, so unregistering does nothing.
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: () => {},
  };
  console.info('[lumen] dev browser mock installed (no Tauri bridge) — design-QA mode');
}
