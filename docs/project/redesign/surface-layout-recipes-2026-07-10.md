# Surface Layout Recipes (2026-07-10) — full-window redesign

Companion to `desktop-redesign-direction-2026-07-10.md` and
`competitive-feature-deep-dive.md`. Web-researched surface-level layout +
interaction recipes for the LUM-0034 full redesign (all windows/tabs incl.
Pulse). Drives the shared UI kit (`components/ui/`) + per-surface work.

## 1. Pulse — floating mini-recorder (two-state)

- **Active (default):** horizontal glass pill ~140–220×36–44px, bottom-anchored,
  draggable, always-on-top. L→R: slow-pulse rec dot (1–1.5s, not blink) · mono
  timer · live level meter / 3–5 bar equalizer (the emotional "it's hearing you"
  anchor) · pause · stop (always visible, never in a menu) · expand chevron.
- **Hover-peek:** grows upward into a ~320px card with last 1–2 caption lines +
  active speaker name/color + larger Pause/Stop + Open. Collapses on mouse-out.
- **Idle:** shrink to a single 44px mic button / slim Start pill.
- Dim to ~60% when app unfocused (ambient, not modal). Color-shift the meter red
  on low input / muted mic (Krisp pattern).
- Avoid: caption text in the resting pill; tiny stop target; grabbing focus.

## 2. Session detail — transcript reading view (two-pane, summary-primary)

- Header: inline-editable title · date · duration · language chip · participant
  avatars · right actions (Share/Copy/Export/Ask-AI).
- Primary pane ~60%: AI output — TL;DR → action items (owner+due checkboxes) →
  decisions → topic-sectioned notes. **Default focus** (it's why they opened it).
- Secondary pane ~40%: verbatim transcript, line = avatar·speaker·timestamp·text,
  speaker-color left border; search + speaker filter atop.
- **Transcript-as-navigation:** click line → seek; current line highlighted +
  auto-scrolled (karaoke). Sticky bottom player (scrub/play/speed), never scrolls.
- Two-way link: hover action item / cited claim → highlight source line.
- Narrow width → tabbed Summary / Transcript / Ask-AI. Docked "ask this meeting"
  chat is now standard.
- Avoid: 3-pane wall; transcript as default landing; player detached from transcript.

## 3. Meetings library — list default, date-grouped

- Top bar: search + sort (Date default / Duration / Relevance) + filters
  (language/participant/range) + list⇄grid toggle.
- Date-group headers (Today/Yesterday/This week/Earlier), collapsible.
- Row ~64–72px: color/lang accent · title (bold) · one-line AI summary (muted,
  truncated) · right: avatar stack · duration · date · language chip · kebab.
  Hover → quick actions.
- **List (not grid) is the default** for homogeneous scannable items; grid optional.
  One-line AI summary is what makes the archive browsable. Separate empty-library
  vs empty-filter states.
- Avoid: grid default; title+date-only rows; filters that dead-end.

## 4. Sign-in / first-run (privacy-first)

- Single centered glass card: mark · one-line value prop · 2–3 privacy chips
  ("Recordings stay on your Mac", "On-device transcription", "No training on your
  data") · primary auth (Passkey / Google / Apple / email) · Privacy+Terms links.
- Post-auth ≤3 skippable steps: just-in-time mic/system-audio permission (with a
  one-line why) → languages/auto-detect → optional 10s test showing the waveform.
- Avoid: permission wall before value; long forms; pre-checked consent.

## 5. Settings architecture — grouped, progressive disclosure

- Groups by mental model: Account · Capture · Language · Speakers · Privacy & Data
  · Appearance. Essentials first; advanced knobs (diarization threshold, model)
  behind a disclosure. Privacy/Data is its own prominent trust section
  (export / delete-all / retention). Cap nesting at one secondary level.
- Avoid: one giant scroll; data-deletion buried in Account; 3+ disclosure levels.

Sources: Granola (efficient.app), Krisp widget docs, Fathom/tl;dv transcript
layout, NN/g Cards-vs-List + Progressive Disclosure, aiuxdesign privacy-first.
