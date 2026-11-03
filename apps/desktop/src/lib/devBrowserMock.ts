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

import { suggestedModels } from './personalAiModels.js';
import { compareSessionNameText, compareSessionOrdinalText } from './sessionNameCollation.js';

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

// Synthetic account states only; guarded by installDevBrowserMock's DEV/no-Tauri boundary.
let planPreviewPending = false;
let planPreviewConnected = false;
function planPreviewStatus() {
  const scenario = new URLSearchParams(window.location.search).get('planPreview');
  const connected = planPreviewConnected || scenario === 'connected' || scenario === 'permission';
  return {
    available: scenario !== 'unavailable',
    activeAccountId: connected ? 'preview-account' : null,
    accounts: connected
      ? [
          {
            id: 'preview-account',
            label: 'Synthetic ChatGPT account',
            signedIn: true,
            planEnabled: scenario !== 'permission',
          },
        ]
      : [],
    pending: planPreviewPending || scenario === 'pending',
    error: scenario === 'error' ? 'CHATGPT_PLAN_AUTH: Synthetic expired session' : null,
    notice: null,
  };
}

const emptyBackupDestination = () => ({
  destination: '',
  enabled: false,
  automatic: false,
  includeAudio: false,
  includeTranscript: true,
  includeSummary: true,
  includeNotes: true,
  readableContentAcknowledged: false,
  maxBytes: (5 * 1024 ** 3) as number | null,
});
let personalBackupStatus = {
  config: { local: emptyBackupDestination(), cloud: emptyBackupDestination() },
  running: false,
  destinations: (['local', 'cloud'] as const).map((id) => ({
    id,
    savedCount: 0,
    failedCount: 0,
    partialCount: 0,
    paused: false,
    pauseReason: null,
    notice: null,
    lastSavedAt: null,
    lastSavedPath: null,
    lastError: null,
  })),
  savedCount: 0,
  failedCount: 0,
  lastSavedAt: null as number | null,
  lastSavedPath: null as string | null,
  lastError: null as string | null,
};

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
// In-session mutable copy so the design-QA browser can EXERCISE the speaker
// rename/assign/merge flow (they mutate + emit `speaker-updated`, which
// `useSpeakers` listens for → re-fetch). Resets on reload. DEV-only.
type MockSpeaker = {
  id: string;
  meeting_id: string;
  label: string;
  name: string | null;
  match_source: string;
};
let sessionSpeakers: MockSpeaker[] = MOCK_SPEAKERS.map((s) => ({ ...s }));

/**
 * The live simulator emits rows owned by `sim-spk-01…12`, but `speakers_list`
 * only ever returned the `mock-1` fixture speakers — so every simulated caption
 * fell back to the shared "Unknown speaker" label and design QA could not see a
 * named speaker, a speaker chip, or a colour that meant anything.
 *
 * That made the simulator misleading in the one place it matters: it looked
 * exactly like the real "everything is Unknown speaker" defect while being an
 * artifact of the fixture. These rows give the simulated speakers identities so
 * the live surface can actually be evaluated. A deliberate mix: named and
 * recognised, named and manually confirmed, and one left unidentified so the
 * unknown state stays observable too.
 */
function simSpeakerRows(): MockSpeaker[] {
  const names = [
    'Rashid Khan',
    'Ada Lovelace',
    null,
    'Kai',
    'Mira Patel',
    'Tom Okafor',
    'Yui Nakamura',
    'Sofia Rossi',
    'Ben Adler',
    'Nadia Haddad',
    'Leo Martins',
    'Hana Kim',
  ];
  return SIM_SPEAKERS.map((id, index) => ({
    id,
    meeting_id: LIVE_MEETING_ID,
    label: `S${index + 1}`,
    name: names[index] ?? null,
    match_source: names[index] == null ? 'unknown' : index % 3 === 0 ? 'manual' : 'auto',
  }));
}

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
let currentMockSummary = {
  ...MOCK_SUMMARY,
  sections: MOCK_SUMMARY.sections.map((section) => ({ ...section })),
  actionItems: [...MOCK_SUMMARY.actionItems],
  keyTimestamps: MOCK_SUMMARY.keyTimestamps.map((timestamp) => ({ ...timestamp })),
};

/**
 * Synthetic library organisation for the design-QA lane (LUM-0258). Seeded
 * non-empty on purpose: the filters hide themselves when there is nothing to
 * filter by, so an empty seed would make the surface untestable here.
 */
const devFolders: Array<{ id: string; name: string; createdAt: number }> = [
  { id: 'folder-1', name: 'Clients', createdAt: 0 },
  { id: 'folder-2', name: 'Internal', createdAt: 0 },
];
const devTags: Array<{ id: string; name: string; color: string | null; createdAt: number }> = [
  { id: 'tag-1', name: 'Urgent', color: null, createdAt: 0 },
  { id: 'tag-2', name: 'Follow-up', color: null, createdAt: 0 },
];
const devMeetingTags = new Map<string, string[]>();
const devMeetingFolder = new Map<string, string | null>();

// ─── DEV live-session simulator ─────────────────────────────────────────────
// Turns the otherwise-inert mock into a real event bus so the live transcript /
// speaker surfaces can be EXERCISED (streaming partials→finals, speaker turns,
// scroll-follow, active-speaker pulse) in a plain browser — no Tauri build, no
// vendor keys, no owner-gated auth. Synthetic data only; DEV-guarded like the
// rest of this module. Drive it from the console: `__lumenLiveSim.start()` /
// `.stop()`; it also auto-starts when the app calls `start_recording`.
//
// Tauri transport: `listen(event, cb)` registers `cb` via `transformCallback`
// (stored at `window._<id>`) then `invoke('plugin:event|listen',{event,handler:<id>})`.
// Core delivers by calling `window._<id>({event,id,payload})`. We mirror exactly that.
const LIVE_MEETING_ID = 'live-sim';
const eventListeners = new Map<string, Set<number>>();
const cancelledMockChatMeetings = new Set<string>();

function emitEvent(event: string, payload: unknown): void {
  const ids = eventListeners.get(event);
  if (!ids) return;
  const w = window as unknown as Record<string, unknown>;
  for (const id of ids) {
    const fn = w[`_${id}`];
    if (typeof fn === 'function') (fn as (e: unknown) => void)({ event, id, payload });
  }
}

// 12 distinct synthetic speakers so the live UI is stress-tested at the same
// scale as the offline 12-speaker DER verification (LUM-0091).
const SIM_SPEAKERS = Array.from(
  { length: 12 },
  (_, i) => `sim-spk-${String(i + 1).padStart(2, '0')}`
);
const SIM_LINES = [
  'Alright, let me kick us off with the release status for this week.',
  'The Liquid Glass appearance work has fully landed across every surface.',
  'Diarization accuracy is holding up well even with a dozen people talking.',
  'I want to flag one latency concern on the very first word of a new turn.',
  'Good point — the segmentation hop is the lever there, not the threshold.',
  'Can we get the overview bar shipped alongside the participant avatars?',
  'Yes, that is queued right after the transcript polish this sprint.',
  'What about cross-session speaker memory when someone rejoins later?',
  'That is the voiceprint path — it recognises them vendor-agnostically now.',
  'Nice. Let us make sure the quota banner clears when captions recover.',
  'Filed as a follow-up; it needs a small backend resume event first.',
  'Perfect. Anything blocking before we wrap the standup for today?',
];

type SimFinalRow = {
  id: string;
  meeting_id: string;
  start_ms: number;
  end_ms: number;
  language: string;
  speaker_id: string;
  created_at: number;
  text: string;
  speaker_updated_at?: number;
  speaker_update_reason?: string;
};

type SimState = {
  durationMs: number;
  paused: boolean;
  step: number;
  words: number;
  uttStartMs: number;
  timer: number;
  /** Every finalized row, keyed by id — lets `heal()` relabel one in place
   * the same way the real acoustic-heal path patches an already-committed
   * segment's `speaker_id` (LUM-0101 G1). */
  finals: Map<string, SimFinalRow>;
  /** Rows queued for the next `get_transcript_segments_since` poll — mirrors
   * the real pull-delta contract (a row only shows up once the poll lands). */
  sinceQueue: SimFinalRow[];
};
let sim: SimState | null = null;

function startLiveSim(): void {
  stopLiveSim();
  const state: SimState = {
    durationMs: 0,
    paused: false,
    step: 0,
    words: 0,
    uttStartMs: 0,
    timer: 0,
    finals: new Map(),
    sinceQueue: [],
  };
  const TICK = 220;
  state.timer = window.setInterval(() => {
    state.durationMs += TICK;
    emitEvent('recording-state', {
      durationMs: state.durationMs,
      audioLevel: state.paused ? 0 : 0.15 + 0.35 * Math.abs(Math.sin(state.durationMs / 350)),
      muted: false,
      isPaused: state.paused,
    });
    // Native pause writes silence while its recording timeline keeps moving.
    // Continue the heartbeat, but do not invent new words during the pause.
    if (state.paused) return;
    const line = SIM_LINES[state.step % SIM_LINES.length] ?? '';
    const speakerId = SIM_SPEAKERS[state.step % SIM_SPEAKERS.length] ?? 'sim-spk-01';
    const allWords = line.split(' ');
    if (state.words === 0) state.uttStartMs = state.durationMs;
    state.words += 1;
    const shown = allWords.slice(0, state.words).join(' ');
    // Track the heartbeat clock so transcript timestamps match the header's elapsed.
    const startMs = state.uttStartMs;
    if (state.words < allWords.length) {
      // Growing partial for the current utterance.
      emitEvent('transcript-partial', {
        id: `partial:${LIVE_MEETING_ID}`,
        meeting_id: LIVE_MEETING_ID,
        start_ms: startMs,
        end_ms: startMs + state.words * 320,
        language: 'en',
        speaker_id: speakerId,
        text: shown,
      });
    } else {
      // Finalize the utterance, then advance to the next speaker.
      const row: SimFinalRow = {
        id: `seg-${LIVE_MEETING_ID}-${state.step}`,
        meeting_id: LIVE_MEETING_ID,
        start_ms: startMs,
        end_ms: startMs + allWords.length * 320,
        language: 'en',
        speaker_id: speakerId,
        created_at: BASE + state.durationMs,
        text: line,
      };
      state.finals.set(row.id, row);
      emitEvent('transcript-segment', row);
      state.step += 1;
      state.words = 0;
    }
  }, TICK);
  sim = state;
}

function stopLiveSim(): void {
  if (sim) {
    window.clearInterval(sim.timer);
    sim = null;
  }
}

/**
 * Models the acoustic-relabel-heal path (LUM-0101 G1): relabels the most
 * recently finalized row to `toSpeakerId` (default: the next speaker in
 * rotation) and fires `speaker-heal`, exactly like a real vendor re-label
 * merge — proves an already-rendered row updates LIVE instead of staying
 * wrong until the recording stops. Returns the healed row's id, or `null`
 * when there is nothing to heal yet.
 */
function healLastSpeaker(toSpeakerId?: string): string | null {
  if (!sim || sim.finals.size === 0) return null;
  const rows = [...sim.finals.values()];
  const last = rows[rows.length - 1];
  if (!last) return null;
  const target =
    toSpeakerId ?? SIM_SPEAKERS[(SIM_SPEAKERS.indexOf(last.speaker_id) + 1) % SIM_SPEAKERS.length];
  const healed: SimFinalRow = {
    ...last,
    speaker_id: target ?? last.speaker_id,
    // Faithful to the real acoustic-heal path, which stamps this reason so the
    // frontend shows the "auto-corrected" marker (LUM-0101 G2).
    speaker_updated_at: BASE + sim.durationMs,
    speaker_update_reason: 'acoustic_relabel_heal',
  };
  sim.finals.set(healed.id, healed);
  sim.sinceQueue.push(healed);
  emitEvent('speaker-heal', LIVE_MEETING_ID);
  return healed.id;
}

const VOICEPRINT_CONSENT_MOCK_TEXT = `**Sync your voice across your devices**

Lumen can recognise **your own voice** on your other devices, so speakers you've
named stay named everywhere you use Lumen.

To do this, Lumen creates a **voiceprint** — a mathematical model of your voice.
A voiceprint is **biometric data** (a special category of personal data under
GDPR). Here's exactly how it's handled:

- Your voiceprint is **encrypted on this device** before it ever leaves it. Lumen's
  servers store only the encrypted version and **can never read it** — we don't hold
  the key.
- The key is protected by a **recovery passphrase that only you know**. On a new
  device, you enter that passphrase to restore recognition.
- **If you lose the passphrase, your synced voiceprint can't be recovered** — you'll
  simply re-enrol on the new device. We can't recover it for you, by design.
- This covers **your own voice only**. Voices of other people in your meetings are
  **never** synced to the cloud.
- You can **turn this off and delete the cloud copy at any time** in Settings. Turning
  it off is as easy as turning it on.

☐ I explicitly consent to Lumen creating and syncing an encrypted voiceprint of my
voice as described above.`;

let voiceprintSyncMockState = {
  consentText: VOICEPRINT_CONSENT_MOCK_TEXT,
  consentVersion: 'voiceprint-sync-v1',
  consented: false,
  grantedAtMs: null as number | null,
  consentedAppVersion: null as string | null,
  selfProfileId: null as string | null,
  profiles: [
    { id: 'vp-me', name: 'Numan', isSelf: false },
    { id: 'vp-colleague', name: 'Rahim', isSelf: false },
  ],
  egressArmed: false,
  pendingWipes: 0,
  escrowSet: false,
};

/**
 * LUM-0270 — make the mic-only failure reachable in the design-QA lane.
 *
 * The browser cannot revoke a macOS Screen Recording grant, so the state that
 * produced a 39-minute mic-only recording had no way to be looked at here at
 * all. `?sysaudio=blocked` makes `start_recording` and the live toggle answer
 * the way the recorder answers when the OS refuses, which is enough to review
 * the banner in both themes. It changes nothing else, and like the rest of this
 * file it exists only in a dev browser build.
 */
function systemAudioBlockedInQaLane(): boolean {
  try {
    return new URLSearchParams(globalThis.location?.search ?? '').get('sysaudio') === 'blocked';
  } catch {
    return false;
  }
}

const QA_SYSTEM_AUDIO_REASON =
  'macOS Screen Recording permission not granted — open System Settings → Privacy & Security → Screen & System Audio Recording, enable Lumen, then restart the app.';
// LUM-0269 design-QA: the transcript-backup section has four distinct states
// (no sync, locked, backing-up-without-escrow, fully on) and each needs to be
// reachable in the browser lane. Starting locked is deliberate — that is what a
// reinstalled machine actually looks like, and it is the state the section was
// built for.
let transcriptBackupMockState = {
  syncConfigured: true,
  keyPresent: false,
  escrowSet: false,
  escrowSetAtMs: null as number | null,
  recordingsStayOnDevice: true,
  minPassphraseChars: 10,
};

function mockInvoke(cmd: string, args?: unknown): Promise<unknown> {
  // Event plugin: `listen` records the (event → handler-id) mapping so the live
  // simulator can dispatch to it; the rest are inert.
  if (cmd === 'plugin:event|listen') {
    const a = (args ?? {}) as { event?: string; handler?: number };
    if (a.event && typeof a.handler === 'number') {
      const set = eventListeners.get(a.event) ?? new Set<number>();
      set.add(a.handler);
      eventListeners.set(a.event, set);
      return Promise.resolve(a.handler);
    }
    return Promise.resolve(0);
  }
  if (cmd.startsWith('plugin:event|')) return Promise.resolve(null);

  // Live-session lifecycle → drive the simulator.
  if (cmd === 'start_recording') {
    startLiveSim();
    const blocked = systemAudioBlockedInQaLane();
    return Promise.resolve({
      meetingId: LIVE_MEETING_ID,
      systemAudioActive: !blocked,
      systemAudioWarning: blocked ? QA_SYSTEM_AUDIO_REASON : null,
    });
  }
  if (cmd === 'check_screen_recording_permission') {
    return Promise.resolve(!systemAudioBlockedInQaLane());
  }
  if (cmd === 'request_screen_recording_permission') {
    return Promise.resolve(false);
  }
  if (cmd === 'set_capture_system_audio_live') {
    const enabled = ((args ?? {}) as { enabled?: boolean }).enabled === true;
    const blocked = enabled && systemAudioBlockedInQaLane();
    const payload = {
      systemAudioActive: enabled && !blocked,
      systemAudioWarning: blocked ? QA_SYSTEM_AUDIO_REASON : null,
    };
    emitEvent('system-audio-live-changed', payload);
    return Promise.resolve(payload);
  }
  if (cmd === 'stop_recording') {
    stopLiveSim();
    emitEvent('recording-stopped', LIVE_MEETING_ID);
    return Promise.resolve(null);
  }
  if (cmd === 'pause_recording') {
    if (sim) sim.paused = true;
    return Promise.resolve(null);
  }
  if (cmd === 'resume_recording') {
    if (sim) sim.paused = false;
    return Promise.resolve(null);
  }
  if (cmd === 'get_recording_duration_ms') return Promise.resolve(sim?.durationMs ?? 0);
  if (cmd === 'get_audio_level') return Promise.resolve(sim && !sim.paused ? 0.25 : 0);
  if (cmd === 'is_recording_active') return Promise.resolve(sim != null);
  if (cmd === 'get_active_meeting_id') return Promise.resolve(sim != null ? LIVE_MEETING_ID : null);

  if (cmd === 'get_personal_backup_storage')
    return Promise.resolve({
      appData: { bytes: 4096, complete: true, error: null },
      recordings: { bytes: 0, complete: true, error: null },
      destinations: (['local', 'cloud'] as const).map((id) => ({
        id,
        usage: { bytes: 0, complete: true, error: null },
        freeBytes: null,
        maxBytes: personalBackupStatus.config[id].maxBytes,
      })),
    });
  if (cmd === 'preview_personal_backup_cleanup')
    return Promise.resolve({
      destinationId: (args as { destinationId: string }).destinationId,
      revisions: [],
      complete: true,
      notice: 'Synthetic preview only.',
      deletionAvailable: false,
      token: null,
    });
  if (cmd === 'get_personal_backup_status') return Promise.resolve(personalBackupStatus);
  if (cmd === 'set_personal_backup_config') {
    const config = (args as { config: typeof personalBackupStatus.config }).config;
    personalBackupStatus = { ...personalBackupStatus, config: { ...config } };
    return Promise.resolve(personalBackupStatus);
  }
  if (cmd === 'cleanup_personal_backups')
    return Promise.reject(
      new Error('Browser preview cannot delete backup files. Use the desktop app.')
    );
  if (cmd === 'run_personal_backup') {
    return Promise.reject(
      new Error('Browser preview cannot write backup files. Use the desktop app.')
    );
  }
  if (cmd === 'get_settings' || cmd === 'get_settings_boot') {
    return Promise.resolve(currentSettings);
  }
  if (cmd === 'get_chatgpt_plan_status') return Promise.resolve(planPreviewStatus());
  if (cmd === 'start_chatgpt_plan_sign_in') {
    planPreviewPending = true;
    return Promise.resolve(planPreviewStatus());
  }
  if (cmd === 'cancel_chatgpt_plan_sign_in' || cmd === 'disconnect_chatgpt_plan_account') {
    planPreviewPending = false;
    planPreviewConnected = false;
    return Promise.resolve(planPreviewStatus());
  }
  if (cmd === 'select_chatgpt_plan_account') return Promise.resolve(planPreviewStatus());
  if (cmd === 'list_chatgpt_plan_models') {
    if (!planPreviewStatus().accounts[0]?.planEnabled)
      return Promise.reject(new Error('CHATGPT_PLAN_AUTH: Synthetic disconnected account'));
    return Promise.resolve(
      suggestedModels
        .filter((model) => model.provider === 'openai')
        .map((model) => ({ ...model, provider: 'chatgpt-plan' }))
    );
  }
  if (cmd === 'save_settings') {
    // The real command persists + returns the saved settings; mirror that so the UI
    // reflects the change (see `currentSettings`). `useSettings` calls it as
    // `save_settings({ settings })`.
    const saved = (args as { settings?: Record<string, unknown> } | undefined)?.settings;
    if (saved) currentSettings = { ...MOCK_SETTINGS, ...saved };
    return Promise.resolve(currentSettings);
  }
  // Only managed previews expose configured-but-signed-out account controls.
  // Personal previews retain the same no-account setup as the native edition.
  if (cmd === 'get_supabase_auth_status') {
    return Promise.resolve({
      signedIn: false,
      userId: null,
      userEmail: null,
      supabaseUrlConfigured: ['true', '1'].includes(
        import.meta.env.VITE_LUMEN_MANAGED_RELEASE ?? ''
      ),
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
  // Library organisation (LUM-0258). Without these the design-QA lane cannot
  // reach the folder and tag filters at all — they hide themselves when nothing
  // exists to filter by, so the surface silently does not appear. That is
  // exactly the "a new surface an operator would not think to check" gap the
  // testing guide names.
  if (cmd === 'list_folders') return Promise.resolve(devFolders);
  if (cmd === 'list_tags') return Promise.resolve(devTags);
  if (cmd === 'create_folder') {
    const name = String((args as { name?: string } | undefined)?.name ?? '').trim();
    const existing = devFolders.find((f) => f.name.toLowerCase() === name.toLowerCase());
    if (existing) return Promise.resolve(existing);
    const folder = { id: `folder-${devFolders.length + 1}`, name, createdAt: Date.now() };
    devFolders.push(folder);
    return Promise.resolve(folder);
  }
  if (cmd === 'create_tag' || cmd === 'tag_meeting') {
    const a = (args ?? {}) as { name?: string; meetingId?: string };
    const name = String(a.name ?? '').trim();
    let tag = devTags.find((t) => t.name.toLowerCase() === name.toLowerCase());
    if (!tag) {
      tag = { id: `tag-${devTags.length + 1}`, name, color: null, createdAt: Date.now() };
      devTags.push(tag);
    }
    if (cmd === 'tag_meeting' && a.meetingId) {
      const on = devMeetingTags.get(a.meetingId) ?? [];
      if (!on.includes(tag.id)) devMeetingTags.set(a.meetingId, [...on, tag.id]);
    }
    return Promise.resolve(tag);
  }
  if (cmd === 'tags_for_meeting') {
    const id = String((args as { meetingId?: string } | undefined)?.meetingId ?? '');
    const ids = devMeetingTags.get(id) ?? [];
    return Promise.resolve(devTags.filter((t) => ids.includes(t.id)));
  }
  if (cmd === 'untag_meeting') {
    const a = (args ?? {}) as { meetingId?: string; tagId?: string };
    const on = devMeetingTags.get(String(a.meetingId)) ?? [];
    devMeetingTags.set(
      String(a.meetingId),
      on.filter((t) => t !== a.tagId)
    );
    return Promise.resolve(null);
  }
  if (cmd === 'set_meeting_folder') {
    const a = (args ?? {}) as { meetingId?: string; folderId?: string | null };
    if (a.meetingId) devMeetingFolder.set(a.meetingId, a.folderId ?? null);
    return Promise.resolve(null);
  }
  if (cmd === 'delete_folder' || cmd === 'delete_tag') return Promise.resolve(null);
  if (cmd === 'search_meetings_page') {
    const a = (args ?? {}) as {
      query?: string | null;
      from_ms?: number | null;
      to_ms?: number | null;
      language?: string | null;
      sort?: 'newest' | 'oldest' | 'name' | 'longest';
      page?: number;
      page_size?: number;
      pageSize?: number;
    };
    const q = (a.query ?? '').trim().toLowerCase();
    const base = MOCK_SESSIONS.filter((session) => {
      if (q && !session.title.toLowerCase().includes(q)) return false;
      if (a.from_ms != null && session.createdAt < a.from_ms) return false;
      if (a.to_ms != null && session.createdAt > a.to_ms) return false;
      return true;
    });
    const languages = Array.from(
      new Set(
        base.flatMap((session) => {
          const declared = session.declaredLanguage?.toLowerCase();
          const detected = session.detectedLanguage?.toLowerCase();
          return [declared && declared !== 'auto' ? declared : null, detected].filter(
            (value): value is string => Boolean(value)
          );
        })
      )
    ).sort();
    const language = (a.language ?? '').trim().toLowerCase();
    const filtered = base.filter(
      (session) =>
        !language ||
        session.declaredLanguage?.toLowerCase() === language ||
        session.detectedLanguage?.toLowerCase() === language
    );
    filtered.sort((left, right) => {
      switch (a.sort) {
        case 'oldest':
          return left.createdAt - right.createdAt || compareSessionOrdinalText(left.id, right.id);
        case 'name':
          return (
            compareSessionNameText(left.title, right.title) ||
            right.createdAt - left.createdAt ||
            compareSessionOrdinalText(right.id, left.id)
          );
        case 'longest':
          return (
            (right.durationMs ?? 0) - (left.durationMs ?? 0) ||
            right.createdAt - left.createdAt ||
            compareSessionOrdinalText(right.id, left.id)
          );
        default:
          return right.createdAt - left.createdAt || compareSessionOrdinalText(right.id, left.id);
      }
    });
    const pageSize = Math.min(50, Math.max(1, Math.trunc(a.page_size ?? a.pageSize ?? 20)));
    const totalPages = Math.max(1, Math.ceil(filtered.length / pageSize));
    const page = Math.min(totalPages, Math.max(1, Math.trunc(a.page ?? 1)));
    const start = (page - 1) * pageSize;
    return Promise.resolve({
      items: filtered.slice(start, start + pageSize),
      total: filtered.length,
      unfilteredTotal: base.length,
      availableLanguages: languages,
      page,
      pageSize,
    });
  }
  if (cmd === 'get_meeting') {
    const gid = (args ?? {}) as { id?: string };
    if (gid.id === LIVE_MEETING_ID) {
      // A coherent LIVE meeting so SessionDetail enters its live path (streaming
      // transcript, active-speaker, live header) instead of a completed-session view.
      return Promise.resolve({
        id: LIVE_MEETING_ID,
        title: 'Live session — 12-speaker sim',
        status: 'recording',
        createdAt: BASE,
        startedAt: BASE,
        endedAt: null,
        durationMs: sim?.durationMs ?? 0,
        segmentCount: 0,
        speakerCount: 12,
        declaredLanguage: 'en',
        detectedLanguage: 'en',
      });
    }
    return Promise.resolve(MOCK_SESSIONS.find((s) => s.id === gid.id) ?? MOCK_SESSIONS[0]);
  }
  // Recap fixture so the Recap tab renders populated (not the empty state).
  if (cmd === 'get_summary') return Promise.resolve(currentMockSummary);
  if (cmd === 'generate_summary') {
    const generationArgs = (args ?? {}) as {
      template?: string;
      outputLanguage?: string;
      detailLevel?: string;
      meetingId?: string;
    };
    const meetingId = generationArgs.meetingId ?? 'mock-1';
    emitEvent('summarization-started', { meetingId });
    window.setTimeout(() => {
      currentMockSummary = {
        ...currentMockSummary,
        id: `sum-generated-${Date.now()}`,
        title: 'Weekly product sync — decision brief',
        template: generationArgs.template ?? currentMockSummary.template,
        outputLanguage: generationArgs.outputLanguage ?? currentMockSummary.outputLanguage,
        detailLevel: generationArgs.detailLevel ?? currentMockSummary.detailLevel,
        createdAt: Date.now(),
        sections: currentMockSummary.sections.map((section, index) => ({
          ...section,
          id: `${section.id}-generated-${index}`,
          content:
            index === 0
              ? '- Appearance work is ready to ship; transcript-tab polish remains the final follow-up. [00:04-00:18, 00:38-00:43]'
              : section.content,
        })),
      };
      emitEvent('summary-complete', { meetingId });
    }, 240);
    return Promise.resolve(null);
  }
  if (cmd === 'list_summary_versions') {
    const versions = [
      {
        id: currentMockSummary.id,
        template: currentMockSummary.template,
        outputLanguage: currentMockSummary.outputLanguage,
        detailLevel: currentMockSummary.detailLevel,
        provider: currentMockSummary.provider,
        createdAt: currentMockSummary.createdAt,
      },
      {
        id: MOCK_SUMMARY.id,
        template: 'meeting_minutes',
        outputLanguage: 'en',
        detailLevel: 'concise',
        provider: 'assemblyai_llm_gateway',
        createdAt: MOCK_SUMMARY.createdAt - 86_400_000,
      },
    ];
    return Promise.resolve(
      versions.filter((version, index) => index === 0 || version.id !== versions[0]?.id)
    );
  }
  if (cmd === 'restore_summary_version') {
    currentMockSummary = {
      ...MOCK_SUMMARY,
      id: `sum-restored-${Date.now()}`,
      createdAt: Date.now(),
      sections: MOCK_SUMMARY.sections.map((section) => ({ ...section })),
      actionItems: [...MOCK_SUMMARY.actionItems],
      keyTimestamps: MOCK_SUMMARY.keyTimestamps.map((timestamp) => ({ ...timestamp })),
    };
    return Promise.resolve(currentMockSummary);
  }
  if (cmd === 'sync_summary_document') {
    const syncArgs = (args ?? {}) as {
      title?: string;
      sections?: Array<{ title: string; content: string }>;
      actionItems?: string[];
    };
    currentMockSummary = {
      ...currentMockSummary,
      title: syncArgs.title ?? currentMockSummary.title,
      sections: (syncArgs.sections ?? []).map((section, index) => {
        const base =
          currentMockSummary.sections[index] ??
          currentMockSummary.sections[0] ??
          MOCK_SUMMARY.sections[0];
        if (!base) throw new Error('Mock summary section fixture is empty');
        return {
          ...base,
          id: `mock-merged-section-${index}`,
          title: section.title,
          content: section.content,
        };
      }),
      actionItems: syncArgs.actionItems ?? currentMockSummary.actionItems,
    };
    return Promise.resolve(currentMockSummary);
  }
  if (cmd === 'list_personal_ai_models') {
    const provider = (args as { provider: string }).provider;
    return Promise.resolve(suggestedModels.filter((choice) => choice.provider === provider));
  }
  if (cmd === 'send_personal_chat') {
    const { requestId } = args as { requestId: string };
    return new Promise((resolve, reject) =>
      window.setTimeout(() => {
        if (cancelledMockChatMeetings.delete(requestId)) reject('Response stopped.');
        else resolve('Synthetic browser preview answer. No provider request was made.');
      }, 800)
    );
  }
  if (cmd === 'cancel_personal_chat') {
    cancelledMockChatMeetings.add((args as { requestId: string }).requestId);
    return Promise.resolve(null);
  }
  if (cmd === 'list_chat_messages') return Promise.resolve([]);
  if (cmd === 'send_chat_message') {
    const messageId = `mock-chat-${Date.now()}`;
    const chatArgs = (args ?? {}) as { meetingId?: string; content?: string };
    const meetingId = chatArgs.meetingId ?? 'mock-1';
    cancelledMockChatMeetings.delete(meetingId);
    window.setTimeout(() => {
      if (cancelledMockChatMeetings.delete(meetingId)) return;
      emitEvent('chat-response', {
        meetingId,
        messageId: `${messageId}-answer`,
        content:
          'The appearance work is ready to ship, while transcript-tab polish remains the only stated follow-up. Ada committed to pick it up this week. [00:04-00:18, 00:38-00:43]',
      });
    }, 120);
    return Promise.resolve(messageId);
  }
  if (cmd === 'cancel_chat_response') {
    const chatArgs = (args ?? {}) as { meetingId?: string };
    cancelledMockChatMeetings.add(chatArgs.meetingId ?? 'mock-1');
    return Promise.resolve(null);
  }
  if (cmd === 'clear_chat_messages') return Promise.resolve(null);
  if (cmd === 'list_notes') return Promise.resolve([]);
  if (cmd === 'add_note') {
    const noteArgs = (args ?? {}) as {
      meetingId?: string;
      text?: string;
      timestampMs?: number;
    };
    return Promise.resolve({
      id: `mock-note-${Date.now()}`,
      meetingId: noteArgs.meetingId ?? 'mock-1',
      timestampMs: noteArgs.timestampMs ?? 0,
      transcriptSegmentId: null,
      text: noteArgs.text ?? '',
      createdAt: Date.now(),
      updatedAt: Date.now(),
    });
  }
  if (cmd === 'speakers_list') {
    const a = (args ?? {}) as Record<string, unknown>;
    const meeting = String(a.meeting_id ?? a.meetingId ?? '');
    // The live simulator owns its own speakers; the fixture sessions own theirs.
    if (meeting === LIVE_MEETING_ID) return Promise.resolve(simSpeakerRows());
    return Promise.resolve(sessionSpeakers);
  }
  // Speaker correction flow (design-QA): mutate the in-session speakers and emit
  // `speaker-updated` (meetingId payload) so `useSpeakers` re-fetches, exactly like
  // the real Rust path. Args are read loosely (snake_case + camelCase).
  if (
    cmd === 'speaker_rename' ||
    cmd === 'speaker_assign_voice' ||
    cmd === 'speaker_merge' ||
    cmd === 'speaker_correct_lines'
  ) {
    const a = (args ?? {}) as Record<string, unknown>;
    const targetId = String(a.speaker_id ?? a.speakerId ?? a.id ?? a.from_speaker_id ?? '');
    const newName = a.name != null ? String(a.name) : null;
    const target = sessionSpeakers.find((s) => s.id === targetId);
    if (cmd === 'speaker_rename' && target && newName) {
      target.name = newName;
      target.match_source = 'manual';
    } else if (cmd === 'speaker_assign_voice' && target) {
      const prof = MOCK_VOICE_PROFILES.find(
        (p) => p.id === String(a.profile_id ?? a.profileId ?? '')
      );
      target.name = prof?.name ?? newName ?? target.name;
      target.match_source = 'manual';
    } else if (cmd === 'speaker_merge') {
      const intoId = String(a.into_speaker_id ?? a.intoSpeakerId ?? a.target_id ?? '');
      sessionSpeakers = sessionSpeakers.filter((s) => s.id !== targetId || s.id === intoId);
    }
    const meetingId = String(a.meeting_id ?? a.meetingId ?? 'mock-1');
    emitEvent('speaker-updated', meetingId);
    return Promise.resolve({ ok: true });
  }
  // LUM-0251/owner report: transcript line text edit (design-QA). Mirrors the
  // real command's span-overlap rule — the earliest matching row takes the
  // corrected text, any others in the span are emptied — against the
  // in-memory fixture so a Save in the browser lane is actually visible on
  // reload of the row, not just a Tauri call that vanishes into the mock.
  if (cmd === 'edit_transcript_line_text') {
    const a = (args ?? {}) as Record<string, unknown>;
    const startMs = Number(a.start_ms ?? a.startMs ?? 0);
    const endMs = Number(a.end_ms ?? a.endMs ?? 0);
    const text = String(a.text ?? '').trim();
    const matches = MOCK_TRANSCRIPT.filter(
      (seg) => !(seg.end_ms <= startMs || seg.start_ms >= endMs)
    ).sort((x, y) => x.start_ms - y.start_ms);
    matches.forEach((seg, i) => {
      seg.text = i === 0 ? text : '';
    });
    return Promise.resolve(null);
  }
  // Voice-library profiles so the Speaker Studio list renders populated.
  if (cmd === 'list_voice_library_profiles') return Promise.resolve(MOCK_VOICE_PROFILES);
  // Full transcript for design QA; the incremental "since" poll has nothing new.
  // The live session starts empty — the simulator streams finals in via events.
  if (cmd === 'get_transcript_segments') {
    const tid = (args ?? {}) as { id?: string; meetingId?: string; meeting_id?: string };
    if ((tid.id ?? tid.meetingId ?? tid.meeting_id) === LIVE_MEETING_ID) return Promise.resolve([]);
    return Promise.resolve(MOCK_TRANSCRIPT);
  }
  if (cmd === 'get_transcript_segments_since') {
    const sid = (args ?? {}) as { id?: string; meetingId?: string; meeting_id?: string };
    if ((sid.id ?? sid.meetingId ?? sid.meeting_id) === LIVE_MEETING_ID && sim) {
      const rows = sim.sinceQueue;
      sim.sinceQueue = [];
      return Promise.resolve(rows);
    }
    return Promise.resolve([]);
  }
  // Acoustic diagnostics: idle in the browser (no live recording).
  if (cmd === 'get_acoustic_diagnostics') return Promise.resolve(null);

  // LUM-0120 design-QA: clip export succeeds silently (no filesystem in the
  // browser; the save dialog is also mocked upstream by plugin-dialog absence).
  if (cmd === 'export_clip') return Promise.resolve(null);
  if (cmd === 'export_audio') return Promise.resolve(null);
  // LUM-0079 design-QA: stateful voiceprint-sync mock so the full opt-in →
  // withdraw flow is exercisable in the browser.
  if (cmd === 'get_voiceprint_sync_state') return Promise.resolve({ ...voiceprintSyncMockState });
  if (cmd === 'enable_voiceprint_sync') {
    const selfId = (args as { selfProfileId?: string } | undefined)?.selfProfileId ?? null;
    voiceprintSyncMockState = {
      ...voiceprintSyncMockState,
      consented: true,
      grantedAtMs: 1_790_000_000_000,
      consentedAppVersion: '0.9.0-mock',
      selfProfileId: selfId,
      profiles: voiceprintSyncMockState.profiles.map((p) => ({ ...p, isSelf: p.id === selfId })),
    };
    return Promise.resolve({ ...voiceprintSyncMockState });
  }
  if (cmd === 'disable_voiceprint_sync') {
    voiceprintSyncMockState = {
      ...voiceprintSyncMockState,
      consented: false,
      grantedAtMs: null,
      consentedAppVersion: null,
      pendingWipes: 1,
      escrowSet: false,
    };
    return Promise.resolve({ ...voiceprintSyncMockState });
  }
  if (cmd === 'set_voiceprint_recovery_passphrase' || cmd === 'restore_voiceprint_dek') {
    voiceprintSyncMockState = { ...voiceprintSyncMockState, escrowSet: true };
    return Promise.resolve({ ...voiceprintSyncMockState });
  }
  if (cmd === 'get_transcript_backup_state') {
    return Promise.resolve({ ...transcriptBackupMockState });
  }
  if (
    cmd === 'set_transcript_recovery_passphrase' ||
    cmd === 'restore_transcript_key' ||
    cmd === 'reset_transcript_key'
  ) {
    transcriptBackupMockState = {
      ...transcriptBackupMockState,
      keyPresent: true,
      escrowSet: true,
      escrowSetAtMs: 1_790_000_000_000,
    };
    return Promise.resolve({ ...transcriptBackupMockState });
  }
  // Browser mock has no recorded audio: report a well-formed playback failure
  // so the Audio Playback tab renders its honest unavailable card (instead of
  // crashing on the generic null fallthrough).
  if (cmd === 'get_meeting_playback_path') {
    const meetingId = (args as { meetingId?: string } | undefined)?.meetingId ?? 'unknown';
    return Promise.resolve({
      path: null,
      failure: {
        meetingId,
        code: 'no_recording_file',
        message: 'Mock mode has no recorded audio to play.',
      },
    });
  }

  // LUM-0059 design-QA: canned grounded cross-meeting answer so the Ask flow
  // is exercisable in the browser (snippets reference the mock library).
  if (cmd === 'ask_across_meetings') {
    return Promise.resolve({
      reply:
        '- The Liquid Glass appearance work ships this release. [S1 04:12]\n- Daybreak muted text now clears the WCAG AA floor. [S1 04:30-04:55]',
      snippets: [
        {
          meeting_id: 'mock-1',
          meeting_title: 'Weekly product sync',
          meeting_created_at: Date.now() - 86_400_000,
          start_ms: 240_000,
          end_ms: 300_000,
          text: 'liquid glass appearance ships this release; daybreak muted text clears WCAG AA',
        },
      ],
    });
  }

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
    // Mirror real Tauri core: stash the callback at `window._<id>` so the live
    // simulator's `emitEvent` can deliver to it (real core does the same).
    transformCallback: (cb) => {
      counter += 1;
      (window as unknown as Record<string, unknown>)[`_${counter}`] = cb;
      return counter;
    },
    metadata: {
      currentWindow: { label: 'main' },
      currentWebview: { label: 'main' },
    },
  };

  // Console handle so live streaming can be started/stopped manually in the
  // design-QA browser (also auto-starts on `start_recording`).
  (window as unknown as Record<string, unknown>).__lumenLiveSim = {
    start: startLiveSim,
    stop: stopLiveSim,
    heal: healLastSpeaker,
  };

  // The event plugin's `unlisten()` calls `window.__TAURI_EVENT_PLUGIN_INTERNALS__
  // .unregisterListener(...)` directly (not via `invoke`). Without this shim, every
  // `listen()` cleanup — which React 18 StrictMode fires on its dev mount→unmount→
  // remount cycle (useSpeakers, useVoiceLibrary, …) — throws
  // "Cannot read properties of undefined (reading 'unregisterListener')", surfacing
  // the global "Something went wrong" modal on cold boot in the design-QA browser.
  // Mirror core cleanup so React StrictMode's mount/unmount/remount cycle does
  // not leave duplicate callbacks that render one native event twice.
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: (event: string, eventId: number) => {
      const listeners = eventListeners.get(event);
      listeners?.delete(eventId);
      if (listeners?.size === 0) eventListeners.delete(event);
      delete (window as unknown as Record<string, unknown>)[`_${eventId}`];
    },
  };
  console.info('[lumen] dev browser mock installed (no Tauri bridge) — design-QA mode');
}
