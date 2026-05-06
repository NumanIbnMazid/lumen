# Brief 0009 — App Redesign: Sidebar Navigation, Pulse Window, Sessions

> Status: **Design proposal — not yet implemented.**
> Predecessors: 0001-bootstrap, 0002-recording-engine, 0003-live-transcription,
> 0005-system-audio (mixer rewrite — see latest commits).
> Audience: implementer (future Claude Code agent or human) plus the user
> (decision points flagged with **DECIDE**).

---

## 1. Goal

Promote Lumen from a single-window utility into a proper desktop application
without breaking the visual identity it already has.

Specifically:

- A **persistent main window** that opens at the platform's natural maximised
  size, runs full-screen-friendly, and hosts a collapsible left sidebar that
  is the spine of navigation for the rest of the app's lifetime.
- An **independent floating recording window** that opens on demand, stays
  out of the user's way, can grow into a full transcription view, and lets
  the user manage the active session without context-switching back to the
  main window.
- A **Sessions library** that turns every past recording into a navigable
  artifact with a Summary tab, a Transcript tab (live during recording,
  archive afterward), and a Notes tab.
- A **vocabulary** of feature names that is unique-but-relatable, used
  consistently across UI copy, code identifiers, and docs. The user should
  recognise "Pulse", "Echo", "Margins", "Sessions" the same way Apple users
  recognise "Spotlight" or "Stage Manager".

What does **not** change:

- The glassmorphism design language. Same blurs, same gradients, same
  colour palette — just applied to more surfaces.
- The Lumen brand identity (name, logo, indigo→fuchsia gradient).
- The audio capture / mixer / Speechmatics pipeline rewritten in the
  previous fix (briefs 0005 + 0009-audio-pipeline). UI talks to the same
  Tauri commands; the redesign is purely above the IPC seam.
- Settings model, encryption, sidecar, Whisper / Voxtral / Speechmatics
  backends.

---

## 2. The vocabulary

A coherent name system is part of the product, not decoration. Every name
below is *both* a UI label *and* a code identifier — components, routes,
event channels, and DB columns use the same word.

| Concept                        | Name                | Why                                                                    |
| ------------------------------ | ------------------- | ---------------------------------------------------------------------- |
| The app                        | **Lumen**           | Existing — Latin for "light". Don't touch.                             |
| Landing screen                 | **Home**            | Universally understood; no need to be clever with the entry point.     |
| Start-recording action button  | **Spark**           | Light-theme verb, energetic, single syllable. Pairs with Lumen's identity. |
| Recording-in-progress window   | **Pulse**           | Captures the live, wave-driven feel of an active session. Short, ownable. |
| Audio-level visualisation      | **Wave**            | Direct, descriptive; lives inside Pulse.                               |
| Live transcription stream      | **Echo**            | Text echoes speech in real-time. Used both in Pulse and in Session detail. |
| Private notes (timestamped)    | **Margins**         | Notes-in-the-margins of the conversation. Literary, distinct from generic "Notes". |
| Past recordings library        | **Sessions**        | Replaces "Meetings". Pairs with "Spark a Session", "Open Session", "Session 12". |
| Summary tab inside a session   | **Recap**           | Consistent verb-tense with Sessions. Stays a placeholder for now.      |
| Speaker identification flow    | **Voices**          | Currently `SpeakerNameModal` — rename for consistency.                 |
| First-run wizard               | **First Light**     | Onboarding ritual; matches the Lumen metaphor. Existing component renamed. |

**Casing rules in code:**

- Component file: `Pulse.tsx`, `Echo.tsx`, `Margins.tsx`
- React component: `<Pulse />`, `<Echo />`, `<MarginsPanel />`
- Tauri window label: `pulse` (lowercase identifier)
- Tauri event channels: `lumen://pulse/*`, `lumen://echo/segment`,
  `lumen://margins/synced`
- DB tables: `private_note` (column-level — see §7) — internal names stay
  descriptive English. Don't bury the schema under metaphors.

> **DECIDE:** Confirm or veto each name before implementation. If any feels
> wrong, flag it now — renaming after components ship costs more than it
> seems. Easy alternates if you reject one:
> - **Spark** → "Start Session", "Begin", "Capture"
> - **Pulse** → "Studio", "Booth", "Live"
> - **Echo** → "Stream", "Captions", "Transcript"
> - **Margins** → "Notes", "Side Notes", "Memo"
> - **Sessions** → "Meetings", "Library", "Archive"

---

## 3. Information architecture

```
Lumen
├── Home                 ← landing; "Spark" button + recent activity
├── Sessions             ← list of all sessions (live + completed)
│   └── /sessions/:id    ← session detail
│       ├── Recap        ← summary (placeholder)
│       ├── Echo         ← transcript (live during recording, archive after)
│       └── Margins      ← private notes timeline
├── Settings             ← unchanged content; new placement (sidebar item)
└── (Pulse window)       ← independent Tauri window, not in sidebar
```

The sidebar lists only **Home, Sessions, Settings**. Pulse is a window, not a
route — it is summoned by Spark and dismissed by Stop, not by clicking a menu.

---

## 4. Window architecture

The app runs **two Tauri WebviewWindows** when a session is active, and one
when idle.

### 4.1 Main window — `main`

| Property              | Value                                                                |
| --------------------- | -------------------------------------------------------------------- |
| Tauri label           | `main`                                                               |
| Initial size          | Maximised on launch (Tauri `maximized: true` in `tauri.conf.json`)   |
| Min size              | 960 × 640 — collapses sidebar to icons-only below ~1024 px wide      |
| Decorations           | Native title bar (platform-respective)                               |
| Always on top         | No                                                                   |
| Frame style           | macOS: hiddenTitleBar + traffic lights; Windows/Linux: native        |
| Closable while recording | Yes — recording continues in background                          |

### 4.2 Pulse window — `pulse`

Spawned the moment Spark is pressed. Closed when the user presses Stop or
explicitly closes it (recording stops in either case — see §5.4).

| Property              | Value                                                                |
| --------------------- | -------------------------------------------------------------------- |
| Tauri label           | `pulse`                                                              |
| Initial size          | 360 × 480 (compact mode)                                             |
| Expanded size         | 720 × 720 (when Echo is opened)                                      |
| Min size              | 320 × 360                                                            |
| Max size              | Screen size (resizable, maximisable)                                 |
| Decorations           | Native title bar — must be minimisable, resizable, maximisable, closable |
| Always on top         | Off by default; user-toggleable via window menu                      |
| Skip taskbar          | No — must appear in dock / taskbar                                   |
| Position              | Bottom-right of primary screen on first open; remembers last position |

The current `TranscriptOverlay` window (`overlay` label, used by the
"Captions" button) is **retired and replaced by Pulse**. Pulse subsumes
captions plus device picking, mute/pause, Wave, and Margins.

### 4.3 Cross-window state

Recording state lives in Rust (`RecordingHandle`, `TranscriptionHandle`).
Both windows are *views* into that state. Communication uses Tauri events
already wired today plus a few additions (see §7.3). No window-to-window
messaging — both subscribe to the same backend event channels.

---

## 5. Screen-by-screen spec

### 5.1 Main window — chrome

```
┌────────────────────────────────────────────────────────┐
│ ◉ Lumen                                                │ ← title bar
├──────┬─────────────────────────────────────────────────┤
│ ▤    │                                                  │
│ ⌂Home│           Page content (Home / Sessions /        │
│ ⊟Ses.│           Session detail / Settings)             │
│ ⚙Set.│                                                  │
│      │                                                  │
│ ── ──│                                                  │
│ ✦Spark│                                                  │
└──────┴─────────────────────────────────────────────────┘
```

- **Sidebar width:** 240 px expanded / 64 px collapsed. Collapse animation
  220 ms; only icons + tooltips when collapsed.
- **Collapse trigger:** dedicated chevron at the sidebar's top, AND
  automatic collapse below 1024 px viewport width.
- **Sidebar footer:** `Spark` button. Always visible (icon-only when
  collapsed). When a session is already running, the button morphs into a
  pulsing "Recording • 02:14" indicator that re-focuses Pulse on click.
- **Sidebar background:** `glass-strong` on solid `app-bg`. The sidebar is
  a separate elevated surface, not just a sub-region of the page.
- **Hovering a collapsed icon:** show a small tooltip card to the right
  with the menu name (use existing glass tooltip pattern).
- **Active route:** highlighted with the existing indigo→fuchsia gradient
  on the icon background.

### 5.2 Home

A sparse landing page that hints at future content without feeling empty:

- **Hero:** Lumen logo + tagline ("See every meeting clearly.").
- **Primary action:** large `Spark` button (gradient, same visual weight as
  today's Record button).
- **Recent Sessions strip:** horizontal carousel of the 5 most recent
  Sessions (title, duration, date). Click → opens that session's detail
  view. Empty state: "Your first session is one Spark away."
- **Future-content placeholder:** a 2×1 grid of `glass` cards with
  "Coming soon — *Insights*" and "Coming soon — *Voices Library*" titles
  to set the visual rhythm we'll fill in later.

### 5.3 Sessions list (`/sessions`)

- Header: "Sessions" title + count + a single icon button to start Spark.
- **Live row pinned to top** (when a recording is in progress): "● Live —
  2 min in" with quick-jump to Pulse.
- Each row: title (auto-generated if blank — see §7.1), date, duration,
  status pill (Live / Processed / Recording-only), inline rename action.
- Empty state with CTA to Spark.
- Sort dropdown: Newest / Oldest / Longest. Filter chip strip:
  All / This week / This month.
- Search box (titles + transcript text, FTS5 — already on the schema
  roadmap; can launch as title-only search and extend).

### 5.4 Session detail (`/sessions/:id`)

A standard tabbed page on the main window. URL is the source of truth —
direct linking and back/forward must work.

```
┌─ Session 12 — "Q4 sync with Alex" ───── ⋯ ┐
│ Duration 24:18 · Today 14:02 · Live ●     │
├─ [Recap] [Echo] [Margins] ────────────────┤
│                                            │
│  (active tab content)                      │
└────────────────────────────────────────────┘
```

- **Recap tab:** placeholder card with "Recap will appear here once the
  session ends and analysis runs." Wire-up deferred — keep the tab so the
  IA stays consistent.
- **Echo tab:** the live transcript stream. While the session is active
  this view subscribes to `transcript-segment` events and appends rows in
  real time, with an autoscroll lock that releases when the user scrolls
  up. After the session ends, this view loads from `transcript_segment` in
  SQLite and shows the full archive. Speaker labels (when Voices have run)
  appear inline.
- **Margins tab:** the private notes timeline. Each note is anchored to a
  timestamp; rendered alongside the transcript line that was active when
  the note was written (see §6.3 for sync rules). Editable post-recording.

### 5.5 Settings

Existing `SettingsModal` content **moves out of a modal** into a proper
page at `/settings`. Same fields, same `useSettings` hook, same Save
button. Three sections:

1. **Voice & Capture** — mic device, system audio toggle, Screen Recording
   permission status (existing).
2. **Transcription** — backend (Whisper / Voxtral / Speechmatics), language,
   Whisper model picker, API keys (existing).
3. **Intelligence** — LLM provider, Anthropic key, Ollama model, HF token
   (existing).

The current modal stays available as a fallback (e.g. summoned from the
Pulse window's quick-settings menu).

### 5.6 Pulse window (compact mode)

```
┌─ Pulse ────────────── − ◰ ✕ ┐
│ ● Recording   00:42         │  ← live duration ticker
│ ┌─── Wave ───────────────┐  │
│ │ ▁▂▆█▇▅▃▂▁ ▂▄▆ ▃▁ ▄▇▆ │  │  ← real-time RMS bars
│ └─────────────────────────┘  │
│ Mic ▾  JBL TUNE 310C        │  ← device picker (live changeable)
│ ┌──────┐ ┌──────┐ ┌──────┐  │
│ │ Mute │ │Pause │ │ Stop │  │
│ └──────┘ └──────┘ └──────┘  │
│ ┌─────────────────────────┐  │
│ │ Open Echo →             │  │  ← expand button
│ └─────────────────────────┘  │
└─────────────────────────────┘
```

- **Wave:** existing `AudioLevelMeter` upgraded — multiple bars showing the
  RMS envelope of the last ~2 s, refreshing at 30 fps. Visually identical
  language to the current meter; just wider canvas.
- **Mic dropdown:** lists devices from `list_audio_input_devices`. Changing
  device while recording calls a new `change_mic_device` Tauri command
  (see §7.2) that swaps the cpal stream without dropping the session.
- **Mute** vs **Pause**:
  - **Mute** — stops *audio* from being captured but *transcription*
    pipeline keeps running on silence. Useful to drop background chatter
    while the conversation continues without a gap.
  - **Pause** — stops *both* audio capture and transcription cleanly.
    Resume picks up where it left off, with a `[paused 00:14]` marker
    inserted into the Echo timeline. (This is what the existing pause
    does; the rename is for clarity.)
- **Open Echo →** — expands the window from 360×480 to 720×720, swaps
  layout to expanded mode (§5.7).

### 5.7 Pulse window (expanded mode — Echo + Margins)

```
┌─ Pulse — Echo & Margins ────────────────────── − ◰ ✕ ┐
│ ● Recording 03:21 · JBL TUNE 310C · 🔊 Sys audio on  │
│ ┌────── Wave ───────────────────────────────┐        │
│ │ ▁▂▆█▇▅▃▂▁ ▂▄▆ ▃▁ ▄▇▆ ▂▁▃ ▆█▇ ▃▁ ▂▄▆      │        │
│ └────────────────────────────────────────────┘        │
│ ┌── Echo ──────────────┐ ┌── Margins ──────────────┐ │
│ │ 03:01 Speaker 1      │ │ 02:45  - check budget   │ │
│ │   "Let's review the  │ │ 02:58  - alex confirmed │ │
│ │    Q4 numbers..."    │ │ 03:12  ?? slide 7       │ │
│ │                      │ │                          │ │
│ │ 03:14 Speaker 2      │ │ + add note...           │ │
│ │   "I think we should │ │                          │ │
│ │    push the deadline"│ │                          │ │
│ └──────────────────────┘ └──────────────────────────┘ │
│ ┌──────┐ ┌──────┐ ┌──────┐ ┌──────────────────────┐  │
│ │ Mute │ │Pause │ │ Stop │ │ ← Collapse to compact│  │
│ └──────┘ └──────┘ └──────┘ └──────────────────────┘  │
└──────────────────────────────────────────────────────┘
```

- **Echo panel:** identical render path to the Echo tab in Session detail,
  re-used as a component. Subscribes to the same Tauri event channel.
- **Margins panel:** add-note input pinned to the bottom; existing notes
  scroll above it, each anchored to its `timestamp_ms`. Hover shows the
  transcript line that was visible when the note was written.
- **Collapse to compact:** returns to compact mode without stopping.

---

## 6. UX rules

### 6.1 Responsiveness

The main window must work down to 800 × 600. Use Tailwind breakpoints:

| Breakpoint | Behaviour                                                             |
| ---------- | --------------------------------------------------------------------- |
| `xl` ≥1280 | Full sidebar (240 px), full Session detail (Echo + Margins side by side) |
| `lg` 1024–1280 | Full sidebar, Session detail tabs stack on narrower content area  |
| `md` 768–1024  | Sidebar auto-collapses to icons; tabs stack                       |
| `sm` <768  | Sidebar becomes a top hamburger drawer; everything single-column      |

The Pulse window is independent — it has its own internal breakpoint at
~520 px wide where the expanded layout switches Echo above / Margins below.

### 6.2 Glassmorphism inventory

Re-use existing utilities from `index.css`. New utility additions, if any,
are restricted to:

- `.glass-side` — slightly more opaque than `.glass`, sits as the sidebar
  background. (This is the only addition; spec it via existing values, no
  new design tokens.)

Everything else uses `.glass`, `.glass-strong`, `.glass-input`,
`.glass-input-focus`, `.app-bg`. No new colours — all accent colours come
from the existing indigo→fuchsia palette.

### 6.3 Margins ↔ Echo sync rules

- A new note's `timestamp_ms` is the recording's `duration_ms()` at the
  moment the user submits the note.
- A note's "context" — the transcript segment shown alongside it — is
  whichever segment satisfies `start_ms ≤ timestamp_ms ≤ end_ms`. If no
  segment matches at write-time (mid-utterance), the note links to the
  *next* segment that closes after the timestamp.
- Notes survive after the session ends. Editable in Session detail's
  Margins tab.

### 6.4 Keyboard

| Shortcut          | Action                                                  |
| ----------------- | ------------------------------------------------------- |
| `⌘N` / `Ctrl+N`   | Spark a new session (from main window)                  |
| `⌘.` / `Ctrl+.`   | Stop the active session (anywhere)                      |
| `⌘P` / `Ctrl+P`   | Focus Pulse window (or open if hidden)                  |
| `⌘1/2/3`          | Switch sidebar tabs (Home / Sessions / Settings)        |
| `Esc` (in Pulse)  | Collapse expanded mode back to compact                  |

---

## 8. Backend surface changes

### 8.1 Database

Migration `0002_redesign.sql` (single statement-block, additive):

```sql
ALTER TABLE meeting ADD COLUMN started_at INTEGER;
ALTER TABLE meeting ADD COLUMN ended_at   INTEGER;
ALTER TABLE meeting ADD COLUMN duration_ms INTEGER;

CREATE TABLE IF NOT EXISTS private_note (
    id                    TEXT PRIMARY KEY,
    meeting_id            TEXT NOT NULL REFERENCES meeting(id) ON DELETE CASCADE,
    timestamp_ms          INTEGER NOT NULL,
    transcript_segment_id TEXT REFERENCES transcript_segment(id),
    text                  TEXT NOT NULL,
    created_at            INTEGER NOT NULL,
    updated_at            INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_private_note_meeting
    ON private_note(meeting_id, timestamp_ms);
```

`meeting.title` already exists. Auto-fill rule when a session ends:

1. Take the first complete sentence of the first transcript segment.
2. Trim to ≤ 60 chars on a word boundary.
3. Fall back to `Session — <date> <HH:MM>` if no transcript exists.

### 8.2 New Tauri commands

| Command                              | Returns              | Purpose                                  |
| ------------------------------------ | -------------------- | ---------------------------------------- |
| `change_mic_device(name: String)`    | `Result<(), String>` | Hot-swap the mic stream mid-session.     |
| `mute_audio(muted: bool)`            | `Result<(), String>` | Stop/start sample push from the mic only (transcription continues). |
| `list_meetings()`                    | `Vec<MeetingRow>`    | Sessions list. Includes title, duration, status. |
| `get_meeting(id)`                    | `MeetingRow`         | Session detail header.                   |
| `rename_meeting(id, title)`          | `Result<(), String>` | Inline rename from the Sessions list.    |
| `delete_meeting(id)`                 | `Result<(), String>` | Cascade-delete a session and its notes.  |
| `add_private_note(...)`              | `PrivateNoteRow`     | Margin add.                              |
| `update_private_note(...)`           | `PrivateNoteRow`     | Margin edit.                             |
| `delete_private_note(id)`            | `Result<(), String>` | Margin delete.                           |
| `list_private_notes(meeting_id)`     | `Vec<PrivateNoteRow>`| Margin tab load.                         |
| `open_pulse_window(meeting_id)`      | `Result<(), String>` | Replaces `open_overlay_window`.          |
| `focus_pulse_window()`               | `Result<(), String>` | Bring to front.                          |
| `set_pulse_expanded(expanded: bool)` | `Result<(), String>` | Resize Pulse between compact / expanded. |

### 8.3 New Tauri events

| Event                   | Payload                          | Emitted from        |
| ----------------------- | -------------------------------- | ------------------- |
| `recording-state`       | `{ status, duration_ms, muted, paused, system_audio_active, system_audio_warning }` | Rust, every 250 ms while recording |
| `transcript-segment`    | (unchanged — already exists)     | Rust                |
| `margin-added`          | `PrivateNoteRow`                 | Rust                |
| `margin-updated`        | `PrivateNoteRow`                 | Rust                |
| `margin-deleted`        | `{ id }`                         | Rust                |
| `session-ended`         | `{ meeting_id, encrypted_path }` | Rust                |

The single `recording-state` heartbeat replaces today's polling of three
separate Tauri commands every 100 ms (`get_audio_level`,
`get_recording_duration_ms`, etc.). Push beats poll for a multi-window app.

### 8.4 `RecordingHandle` additions

- `mute(muted: bool)` — toggles a `muted` flag inside the mixer that drops
  mic samples at push time but keeps the worker thread running, so the
  transcription clock keeps ticking with silence (matters for Speechmatics
  which wants a continuous stream).
- `change_mic_device(name)` — swap the cpal stream in `mic.rs` without
  touching the mixer or the WAV writer. Implementation: call
  `stop_and_join` on the existing `StreamHandle`, build a new one with the
  new device, replace it inside `ActiveRecording.streams`. Quick and safe
  while the mixer continues to drain whatever the system-audio side has.

---

## 9. Frontend architecture

### 9.1 Routing

Adopt **`react-router-dom` v6**. Cheaper than rolling our own and the
ecosystem cost is one ~12 kB dep. Routes:

```
/                       → <Home />
/sessions               → <SessionsList />
/sessions/:id           → <SessionDetail />     (default tab: "recap")
/sessions/:id/echo      → <SessionDetail tab="echo" />
/sessions/:id/margins   → <SessionDetail tab="margins" />
/settings               → <Settings />
```

Pulse window detects `window.location.search` like the current overlay
does (`?pulse=true&meeting_id=…`) — it renders `<PulseApp />` instead of
the main router.

### 9.2 State

- **`useRecording`** (existing) becomes an event-subscriber over the new
  `recording-state` channel rather than a poll loop. Same return shape.
- **`useSession(id)`** (new) — subscribes to live transcript events when
  the session is the active one, falls back to fetched archive otherwise.
- **`useMargins(meetingId)`** (new) — subscribes to margin events plus the
  initial fetch.
- **`useSidebar()`** (new) — collapse state, persisted to localStorage.

### 9.3 Component map

```
src/
├── App.tsx                      ← router shell + window splitter (Pulse vs Main)
├── windows/
│   ├── Main.tsx                 ← sidebar + <Outlet />
│   └── Pulse.tsx                ← Pulse window root
├── pages/
│   ├── Home.tsx
│   ├── SessionsList.tsx
│   ├── SessionDetail.tsx
│   └── Settings.tsx
├── components/
│   ├── Sidebar.tsx
│   ├── SparkButton.tsx
│   ├── Wave.tsx                 ← was AudioLevelMeter
│   ├── Echo.tsx                 ← live + archive transcript view (shared)
│   ├── Margins.tsx              ← shared between Pulse expanded + Session detail
│   ├── MicPicker.tsx
│   ├── PulseControls.tsx        ← Mute / Pause / Stop / Expand cluster
│   ├── SessionRow.tsx
│   ├── RecapPlaceholder.tsx
│   ├── Voices.tsx               ← was SpeakerNameModal, now a panel
│   └── (existing components kept where still relevant)
├── hooks/
│   ├── useRecording.ts
│   ├── useSession.ts
│   ├── useMargins.ts
│   ├── useSidebar.ts
│   └── useSettings.ts
└── lib/
    └── tauri.ts                 ← typed wrappers around invoke + listen
```

Existing files to retire (move usage, then delete):

- `TranscriptOverlay.tsx` — replaced by `Pulse.tsx` + `Echo.tsx`
- `RecordingControls.tsx` — replaced by `SparkButton.tsx` + `PulseControls.tsx`
- `SettingsModal.tsx` — content moves to `pages/Settings.tsx`; modal kept
  as a thin wrapper around the same fields for the Pulse "quick settings"
  drop-down.

---

## 10. Implementation plan

Six phases. Each phase produces a runnable app — do not merge half a phase.

### Phase A — Foundation (1–2 days)

1. Add `react-router-dom`. Wrap `<App />` in `<BrowserRouter>` (the
   `BrowserRouter` works inside Tauri's webview).
2. Implement `windows/Main.tsx` shell with the new sidebar and `<Outlet />`.
3. Wire `Home`, `SessionsList`, `SessionDetail`, `Settings` as empty pages
   so navigation works end-to-end.
4. Update `tauri.conf.json` to launch `main` window maximised.
5. Migrate `SettingsModal` content into `pages/Settings.tsx` (keep modal
   as a wrapper — see §8.3).
6. Update `MEMORY.md` (or equivalent) with the new vocabulary.

**Done when:** main window opens maximised with collapsible sidebar,
clicking Home / Sessions / Settings navigates correctly, Settings page
saves and loads exactly like today.

### Phase B — Sessions library (1 day)

1. DB migration `0002_redesign.sql`.
2. `list_meetings`, `get_meeting`, `rename_meeting`, `delete_meeting`
   commands.
3. Auto-title rule on session end.
4. Implement `pages/SessionsList.tsx` and the live-row pin.
5. Implement `pages/SessionDetail.tsx` with tab routing (Recap placeholder,
   Echo loaded from archive, Margins placeholder).

**Done when:** completed sessions appear in the list, clicking opens the
detail page with tab routing in the URL, Echo tab shows the existing
archive transcript.

### Phase C — Pulse window (2 days)

1. Implement `windows/Pulse.tsx` rendering compact-mode layout.
2. Replace `open_overlay_window` with `open_pulse_window` (and friends).
3. Wire `Wave` (upgraded `AudioLevelMeter`) and `MicPicker` into the
   compact layout.
4. Implement `change_mic_device`, `mute_audio` Tauri commands + handle
   wiring on `RecordingHandle`.
5. Implement `set_pulse_expanded` resize command + the expanded layout
   (Echo + Margins side-by-side panels — Margins panel is still a stub
   here, filled in Phase D).
6. Replace `RecordingControls` button with the sidebar `Spark` button.
   Spark calls `start_recording` then `open_pulse_window`.

**Done when:** pressing Spark opens Pulse, Pulse stays open across main
window navigation, mic can be hot-swapped, mute toggles capture without
breaking transcription.

### Phase D — Margins (1 day)

1. `private_note` table + IPC commands.
2. `Margins.tsx` component shared between Pulse expanded mode and Session
   detail's Margins tab.
3. `useMargins` hook with live subscriptions.
4. Sync rules from §6.3.

**Done when:** notes added in Pulse appear in real time in the Session
detail Margins tab, every note shows its anchored transcript line on
hover.

### Phase E — Live Echo (½ day)

1. Add the `recording-state` heartbeat event.
2. `useSession(id)` — when `id === active meeting`, subscribe to live
   transcript events; otherwise fetch archive.
3. Echo tab autoscrolls during live, locks on user-scroll.

**Done when:** opening the Session detail mid-recording shows the Echo
tab populating in real time. Both Pulse and Session-detail Echo views
update simultaneously.

### Phase F — Polish (1 day)

1. Responsive breakpoints (sidebar drawer for `<768 px`).
2. Keyboard shortcuts (§6.4).
3. Tooltips on collapsed sidebar.
4. Empty states and skeletons.
5. Voices flow rename + relocation into Session detail (post-recording
   only — replaces today's mid-flight `SpeakerNameModal`).
6. Retire `RecordingControls.tsx`, `TranscriptOverlay.tsx`,
   `SpeakerNameModal.tsx`, modal `SettingsModal` (the wrapper stays).

**Done when:** acceptance criteria below all pass.

---

## 11. Acceptance criteria

A redesign is complete when **all** of these hold:

- [ ] Main window opens maximised on launch, on macOS / Windows / Linux.
- [ ] Sidebar collapses to icons-only and re-expands without layout shift
      in surrounding content.
- [ ] At ≥ 1280 px the sidebar is fully expanded by default; below 1024 px
      it auto-collapses; below 768 px it becomes a hamburger drawer.
- [ ] Clicking Spark from any page opens Pulse and starts a recording
      within 500 ms.
- [ ] Pulse window can be minimised, resized, maximised, and closed
      independently of the main window.
- [ ] Closing Pulse does **not** stop recording. (User can re-summon Pulse
      via the sidebar's "Recording" indicator.)
- [ ] Closing Main window does **not** stop recording.
- [ ] Mic can be changed mid-recording without artifacts in the WAV.
- [ ] Mute drops audio without breaking transcription continuity.
- [ ] Pause inserts a visible `[paused]` marker into the Echo timeline
      and resume picks up cleanly.
- [ ] Sessions list shows every prior recording with title, duration, date.
- [ ] During a live recording, the Sessions list shows the active session
      pinned at top with "● Live".
- [ ] Session detail loads archive transcripts in < 1 s for sessions
      under 60 min.
- [ ] During a live recording, opening the active session's Echo tab in
      the main window shows segments populating in real time.
- [ ] Margins added in Pulse appear in Session detail Margins tab in real
      time (cross-window sync).
- [ ] Every note shows its anchored transcript line on hover.
- [ ] Recap tab renders the placeholder card without errors.
- [ ] Settings page persists and round-trips identical to today's modal.
- [ ] Glassmorphism utilities (`glass`, `glass-strong`, `glass-input`)
      account for ≥ 95 % of new surfaces. No new colour tokens.
- [ ] No deprecated components remain (`TranscriptOverlay`,
      `RecordingControls`, modal-only `SettingsModal`).
- [ ] `cargo check`, `cargo clippy`, `pnpm tsc --noEmit`, `pnpm lint` all
      pass clean on `main`.

---

## 12. Risks and open questions

| # | Risk / question                                                  | Mitigation / decision needed                                      |
| - | ---------------------------------------------------------------- | ----------------------------------------------------------------- |
| 1 | Tauri 2 multi-window event broadcast latency under load          | Validate in Phase C with a 30-min recording. If latency > 200 ms, switch to a shared SQLite watch channel. |
| 2 | `react-router-dom` adds 12 kB; user might prefer no-router       | **DECIDE** — alternative is hash-only routing in ~50 LOC.         |
| 3 | Auto-title rule may produce awkward titles for non-English audio | First-token heuristic + user inline rename. Acceptable.           |
| 4 | Mute vs Pause naming may confuse non-power users                 | Tooltip on each button explains the difference. Decision is final.|
| 5 | macOS hides minimised windows from Cmd-Tab                       | Don't fight the platform. Pulse focus shortcut (`⌘P`) handles it. |
| 6 | Replacing `TranscriptOverlay` mid-roadmap could break the existing "Captions" workflow | Phase C ships Pulse first; only delete `TranscriptOverlay` in Phase F once Pulse covers every use case. |
| 7 | `private_note.transcript_segment_id` may be NULL during live sessions if the segment hasn't been emitted yet | Acceptable — the next-segment fallback in §6.3 backfills on retrieval. |
| 8 | Changing mic mid-recording with Speechmatics — does the WS connection survive? | It does (input is mixed downstream of the WS). Confirmed by reading the mixer pipeline.|
| 9 | Spark while another session is already running                   | Spark button is disabled with a tooltip while a session is active. |
| 10| Naming push-back from user                                       | Names are versioned in this brief; refactor cost is high after Phase A. **DECIDE early.** |

---

## 13. Out of scope for this brief

- Mobile (iPad, iPhone). The responsive breakpoints prepare for it but
  Tauri 2 mobile is not the target now.
- A standalone Voices library across sessions. Today the speaker model is
  scoped to a single meeting.
- Recap (Summary) tab content — deliberately a placeholder per the user
  request.
- Bulk export of Sessions to a third-party tool.
- A right-hand inspector pane on Session detail (a likely future
  improvement, but not part of this redesign).

---

## 14. References

- Existing components touched: `App.tsx`, `RecordingControls.tsx`,
  `TranscriptOverlay.tsx`, `SettingsModal.tsx`, `SpeakerNameModal.tsx`,
  `SummaryView.tsx`, `RecordingPlayer.tsx`, all under
  `apps/desktop/src/`.
- Audio pipeline (already rewritten): `apps/desktop/src-tauri/src/audio/`
  — `mod.rs`, `mixer.rs`, `mic.rs`, `system.rs`.
- Tauri windows: `apps/desktop/src-tauri/src/ipc/transcription.rs`
  (overlay → Pulse rename).
- DB: `apps/desktop/src-tauri/src/db/mod.rs` (additive migration only).
- Glassmorphism utilities: `apps/desktop/src/index.css`.

End of brief.
