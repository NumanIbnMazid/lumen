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
- DB tables: `private_note` (column-level — see §8) — internal names stay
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
already wired today plus a few additions (see §8.3). No window-to-window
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
- Each row: title (auto-generated if blank — see §8.1), date, duration,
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
  (see §8.2) that swaps the cpal stream without dropping the session.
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

## 7. Theming

A name-led theme system lives alongside the vocabulary in §2. Each theme is
a *named lighting condition* that the app could be experiencing — fitting
Lumen's "light" identity. Themes are selectable in Settings, persisted per
user, and follow the OS by default.

### 7.1 Theme catalog

| Key         | Display name | Family       | Mood / when to use                                                          |
| ----------- | ------------ | ------------ | --------------------------------------------------------------------------- |
| `system`    | **Auto**     | meta         | Follows the OS preference. Resolves to `midnight` or `daybreak` at runtime. |
| `midnight`  | **Midnight** | dark         | The current default. Deep near-black with indigo→fuchsia accents.           |
| `eclipse`   | **Eclipse**  | dark / a11y  | Pure black, AAA contrast, minimal saturation. For accessibility & OLED.     |
| `aurora`    | **Aurora**   | dark / vivid | Deep violet/teal washes, more saturated gradients — cinematic, late-night.  |
| `daybreak`  | **Daybreak** | light        | Soft warm whites with the same indigo→fuchsia accent kept faithful.         |
| `solar`     | **Solar**    | light / warm | Cream and sand with amber/coral accents. Reads as "morning desk".           |
| `glacier`   | **Glacier**  | light / cool | Pale ice-blue and white with cool teal accents. Calm, low fatigue.          |

Naming rationale: every theme name is a *state of light* — same metaphor
family as Lumen, Spark, Pulse. They feel like one product.

> **DECIDE:** Keep this set of seven, drop down to the essential four
> (Auto, Midnight, Daybreak, Eclipse), or extend it. Each theme is real
> code (CSS + tokens), so each carries a small but real maintenance cost.
> My recommendation: ship with **Auto, Midnight, Daybreak, Eclipse** at
> launch (4 themes) and add **Aurora, Solar, Glacier** in a follow-up.

### 7.2 Token contract

A theme is a complete set of CSS custom properties on `:root[data-theme="…"]`.
**No component reads a colour directly** — everything routes through the
token. The existing `glass`, `glass-strong`, `glass-input` utilities in
`apps/desktop/src/index.css` are rewritten to consume tokens instead of
hardcoded `rgb(255 255 255 / 0.04)` values.

```css
:root[data-theme="midnight"] {
  /* Backdrop */
  --lumen-bg-deep:        #07070b;
  --lumen-bg-aura-1:      rgba(99, 102, 241, 0.18);   /* indigo */
  --lumen-bg-aura-2:      rgba(168, 85, 247, 0.12);   /* fuchsia */
  --lumen-bg-aura-3:      rgba(56, 189, 248, 0.10);   /* cyan */
  --lumen-noise-opacity:  0.4;

  /* Glass surfaces */
  --lumen-glass-fill:        rgb(255 255 255 / 0.04);
  --lumen-glass-fill-strong: rgb(255 255 255 / 0.06);
  --lumen-glass-border:      rgb(255 255 255 / 0.08);
  --lumen-glass-border-strong: rgb(255 255 255 / 0.10);
  --lumen-glass-blur:        24px;
  --lumen-glass-blur-strong: 40px;
  --lumen-glass-saturate:    140%;
  --lumen-glass-shadow:      0 8px 32px -8px rgb(0 0 0 / 0.5);
  --lumen-glass-shadow-strong: 0 16px 48px -12px rgb(0 0 0 / 0.6);

  /* Text */
  --lumen-text-primary:    rgb(255 255 255 / 0.92);
  --lumen-text-secondary:  rgb(255 255 255 / 0.60);
  --lumen-text-tertiary:   rgb(255 255 255 / 0.40);
  --lumen-text-muted:      rgb(255 255 255 / 0.30);

  /* Accent gradient — Spark / active route / record button */
  --lumen-accent-from:     #818cf8;   /* indigo-400 */
  --lumen-accent-via:      #a855f7;   /* violet-500 */
  --lumen-accent-to:       #d946ef;   /* fuchsia-500 */
  --lumen-accent-glow:     rgba(99, 102, 241, 0.4);

  /* Status */
  --lumen-rec:    #fb7185;   /* rose-400 — recording dot */
  --lumen-success: #34d399;  /* emerald-400 */
  --lumen-warning: #fbbf24;  /* amber-400 */
  --lumen-error:   #fb7185;
}

:root[data-theme="daybreak"] {
  --lumen-bg-deep:        #f7f5f0;
  --lumen-bg-aura-1:      rgba(99, 102, 241, 0.14);
  --lumen-bg-aura-2:      rgba(217, 70, 239, 0.10);
  --lumen-bg-aura-3:      rgba(56, 189, 248, 0.08);
  --lumen-noise-opacity:  0.20;

  --lumen-glass-fill:        rgb(255 255 255 / 0.55);
  --lumen-glass-fill-strong: rgb(255 255 255 / 0.72);
  --lumen-glass-border:      rgb(0 0 0 / 0.06);
  --lumen-glass-border-strong: rgb(0 0 0 / 0.08);
  --lumen-glass-blur:        24px;
  --lumen-glass-blur-strong: 40px;
  --lumen-glass-saturate:    160%;
  --lumen-glass-shadow:      0 8px 32px -8px rgb(15 23 42 / 0.10);
  --lumen-glass-shadow-strong: 0 16px 48px -12px rgb(15 23 42 / 0.14);

  --lumen-text-primary:    rgb(15 23 42 / 0.92);
  --lumen-text-secondary:  rgb(15 23 42 / 0.60);
  --lumen-text-tertiary:   rgb(15 23 42 / 0.42);
  --lumen-text-muted:      rgb(15 23 42 / 0.30);

  --lumen-accent-from:     #6366f1;   /* indigo-500 */
  --lumen-accent-via:      #8b5cf6;
  --lumen-accent-to:       #c026d3;
  --lumen-accent-glow:     rgba(99, 102, 241, 0.30);

  --lumen-rec:    #e11d48;
  --lumen-success: #059669;
  --lumen-warning: #d97706;
  --lumen-error:   #e11d48;
}

/* …Eclipse, Aurora, Solar, Glacier follow the same shape… */
```

The full token list is the *contract*. Adding a new theme means filling in
every token; adding a new token means updating every theme. CI lint
enforces both (see §10 Phase A.5).

### 7.3 Glassmorphism across themes

Glass behaves differently against light vs dark backdrops. The translation
rules:

| Aspect            | Dark themes                                    | Light themes                                    |
| ----------------- | ---------------------------------------------- | ----------------------------------------------- |
| Glass fill        | translucent **white** over dark (`rgba(255,255,255,0.04…0.06)`) | translucent **white** over light (`rgba(255,255,255,0.55…0.72)`) — tinted toward background |
| Glass border      | translucent **white**                          | translucent **black**                           |
| Inset highlight   | white 6 % top edge                             | white 80 % top edge — gives the "frosted" look that light glass needs |
| Outer shadow      | dark (alpha 0.5 over near-black)               | dark (alpha 0.10 over white)                    |
| Backdrop blur     | 24 / 40 px (unchanged across themes)           | 24 / 40 px (unchanged)                          |
| Saturation        | 140 % (dark) / 160 % (light)                   | bumps to compensate for the lighter veil        |

The visual identity (frosted glass over a luminous gradient) is preserved
in every theme. Only the colour values change — never the geometry, blur,
or layout.

### 7.4 Persistence and OS sync

- New setting: `theme: 'system' | 'midnight' | 'eclipse' | 'aurora' | 'daybreak' | 'solar' | 'glacier'`.
- Default: `'system'`.
- Storage: `~/.lumen/config.json`, same path as every other setting.
- The `ThemeProvider` reads the setting on mount, then resolves `'system'`
  via `window.matchMedia('(prefers-color-scheme: dark)')`. It listens for
  changes on that media query so the app re-themes when the OS does — no
  restart, no relaunch.
- The resolved theme is written to `<html data-theme="midnight">`. CSS
  selectors do the rest.

### 7.5 Per-window theming

Both the **Main** window and the **Pulse** window must respect the
selected theme. Because they're separate WebviewWindows, each runs its own
React tree. The `ThemeProvider` hook lives in shared code; each window
reads the same config file via `get_settings`, and Pulse subscribes to a
new `settings-changed` event so changing theme in Settings re-paints Pulse
within ~50 ms without a reload.

### 7.6 Theme picker UI

A new `Appearance` section appears at the top of `Settings`:

```
Appearance
┌──────────────────────────────────────────────────────┐
│ Theme                                                │
│ ┌─────┐ ┌─────┐ ┌─────┐ ┌─────┐ ┌─────┐ ┌─────┐ ┌─────┐│
│ │Auto │ │Midn.│ │Ecl. │ │Aur. │ │Day. │ │Solar│ │Glac.││
│ └─────┘ └─────┘ └─────┘ └─────┘ └─────┘ └─────┘ └─────┘│
│   ●     ○     ○     ○     ○     ○     ○            │
│ Each tile shows a 1-second mini preview of that      │
│ theme's backdrop + a glass card.                     │
└──────────────────────────────────────────────────────┘
```

Tiles are ~96 × 64 px. Selected tile gets the indigo→fuchsia accent ring.
Hovering a tile previews the theme on the *Settings page only* (not the
sidebar) for 600 ms, snapping back unless clicked. This lets the user
audition without committing.

### 7.7 Accessibility & motion

- **Eclipse** is the AAA-contrast option. Every text/background pairing
  in Eclipse must meet WCAG 2.2 AAA (7:1 for body, 4.5:1 for large text).
- **`prefers-reduced-motion`** disables the 200 ms cross-fade when
  switching themes. The DOM still re-paints; only the transition is gone.
- **`prefers-contrast: more`** auto-resolves `'system'` to `'eclipse'`
  when the OS is dark, and to a future "Paper" high-contrast light theme
  when the OS is light. (Paper is out of scope for the initial set —
  flagged in §13.)
- **Keyboard:** the theme picker is a `radiogroup`; arrow keys move,
  Space/Enter selects.

### 7.8 Implementation surface

- New hook: `useTheme()` returning `{ theme, setTheme, resolvedTheme }`.
- New component: `<ThemeProvider />` wraps both `<Main />` and `<Pulse />`
  windows; sets `data-theme` on the document root, listens to system
  pref, listens to `settings-changed`.
- New component: `<ThemePicker />` — the tile grid in Settings.
- New CSS file: `src/themes.css` — one `:root[data-theme="…"]` block per
  theme, imported once at app entry. The existing `index.css` keeps the
  utility classes but their values come from tokens.
- New event: `settings-changed` (Tauri) — emitted from Rust whenever
  `save_settings` succeeds; payload is the full new `Settings` object.
- No new Tauri commands — theme persistence rides on the existing
  `save_settings` flow.

### 7.9 Recording-aware accent (optional, recommended)

The recording dot, the Pulse window's wave, and the active "Recording"
indicator in the sidebar use `--lumen-rec`. In every theme this is a
warm red/rose. While *recording*, an additional CSS class
`data-recording="true"` is set on the document root. Themes can override
specific token values when this class is present — e.g. Aurora can shift
its accent gradient slightly red-ward during recording for ambient
feedback. Optional polish, not a blocker.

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
   as a wrapper — see §9.3).
6. Update `MEMORY.md` (or equivalent) with the new vocabulary.

**Done when:** main window opens maximised with collapsible sidebar,
clicking Home / Sessions / Settings navigates correctly, Settings page
saves and loads exactly like today.

### Phase A.5 — Theming (½–1 day, lands before or with Phase B)

1. Tokenise `index.css`: replace the hardcoded values inside `glass`,
   `glass-strong`, `glass-input`, `app-bg` with `var(--lumen-…)` references.
2. Create `src/themes.css` with the four launch themes — `midnight`,
   `eclipse`, `daybreak`, plus the `system` resolution helper (Aurora,
   Solar, Glacier deferred per the DECIDE note in §7.1).
3. Implement `<ThemeProvider />` and `useTheme()` — resolves `'system'`
   via `matchMedia`, listens for OS changes, sets `data-theme` on `<html>`.
4. Add `theme` field to `Settings` (Rust + TS), default `'system'`.
5. Implement `<ThemePicker />` tile grid; mount as a new "Appearance"
   section at the top of `pages/Settings.tsx`.
6. Emit `settings-changed` event from `save_settings` so Pulse re-paints
   live without a reload.
7. Add a Vitest token-coverage test that fails if any theme block is
   missing a token defined in any other theme block.

**Done when:** every theme renders with no missing tokens; switching
theme in Settings recolours both Main and Pulse windows in < 100 ms;
`'system'` follows the OS preference; no component references a colour
literal outside the token system.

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
      account for ≥ 95 % of new surfaces. No new colour literals — all
      colour comes from the theme tokens defined in §7.2.
- [ ] All four launch themes (`Auto`, `Midnight`, `Eclipse`, `Daybreak`)
      render every page without any missing-token fallbacks.
- [ ] Switching theme from the Settings picker recolours **both** the
      Main and Pulse windows within 100 ms, no reload.
- [ ] With theme set to `Auto`, toggling the OS appearance (Dark ↔ Light)
      re-paints the app within one media-query tick.
- [ ] Eclipse passes WCAG 2.2 **AAA** for body text (≥ 7:1 contrast) on
      every Lumen surface — verified via an automated axe-core check.
- [ ] `prefers-reduced-motion: reduce` removes the theme cross-fade.
- [ ] Theme picker is keyboard-navigable as a `radiogroup`.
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
| 11| Glass surfaces don't read well on light themes (the white-over-white problem) | Light themes use a *tinted* white fill (~55 % alpha) instead of the dark theme's 4 %, plus a thin black border. Spec is in §7.3. Validate with a real screenshot in Phase A.5 before committing the rest. |
| 12| Maintaining seven themes is real work — every new component touches every theme | Token-coverage Vitest in Phase A.5 catches missing tokens. **DECIDE** to launch with four (Auto / Midnight / Eclipse / Daybreak) and add the rest opt-in. |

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
- A dedicated **Paper** high-contrast *light* theme. The launch set
  covers the AAA-contrast case via Eclipse (dark); Paper is its light
  counterpart and is deferred until we have real users requesting it.
- Aurora, Solar, Glacier themes ship after the launch set lands and is
  validated — see the DECIDE note in §7.1.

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
