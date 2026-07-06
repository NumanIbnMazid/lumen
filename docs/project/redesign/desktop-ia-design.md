# Design doc: desktop five-surface IA (LUM-0034 phase B)

Design pass via the devkit loop (UI ticket → design pipeline). Gates the phase C–F surface builds.
Grounded in: the current desktop app (`apps/desktop/src`), the competitive deep dive
(`competitive-feature-deep-dive.md` — the UX-requirements source), the built theme system
(`midnight | eclipse | daybreak | system`, `packages/ui` tokens), and the multilingual-first
positioning (decision 53c773e8). Design doc, not code.

## Problem & principle

The app's functionality is strong but its IA is a flat route list (`Home`, `sessions`, `trash`,
`voices-library`, `account`, `settings`) that doesn't read like a product. Consolidate into **five
surfaces** with one clear job each, reusing existing components. Design principle (Rams / deep-dive):
subtraction — every element earns its pixels; private-by-default; the correction-trained speaker
identity is the visible differentiator.

## The five surfaces (target IA)

Left rail (collapsible), five destinations + a persistent capture affordance:

```
┌──────────────┬──────────────────────────────────────────────┐
│ ● Live       │                                              │
│ ▤ Meetings   │            <active surface>                  │
│ ◍ Speakers   │                                              │
│ ⚙ Automations│                                              │
│ ⚙ Settings   │                                              │
│ ──────────── │                                              │
│ [● Capture]  │  (meeting-detection popup floats globally)   │
└──────────────┴──────────────────────────────────────────────┘
```

### 1. Live Meeting  (`/live`)  — replaces Home + inline transcript
- **Job:** the active/most-recent meeting: live transcript, capture controls, live notes.
- **Reuse:** `LiveTranscript*` stack, `RecordingInputControls`, `LiveCaptionsQuotaBanner`,
  `PlanUsagePanel`.
- **Deep-dive requirements (adopt):**
  - Mic-in-use **meeting-detection popup** (Granola): app-named body, "Take Notes" button,
    dashed border = ad-hoc vs solid = calendar. Floats globally, not just on this surface.
  - **Capture dial** (Fathom/Krisp): transcript-only / audio / audio+video, per meeting.
  - **Pause/resume** floating status widget (Krisp).
  - Mid-meeting **quota WARNING** not silent cutoff (Jamie) — wire to `/me/paid-path-status`.
  - **Language chip:** Auto (with detected language shown once resolved) or manual pick
    (Fireflies-style per-meeting picker) — surfaces LUM-0051.
  - **Personal notes pane** with the Granola black(you)/gray(AI) blend on enhance.
  - View a previous meeting's notes without stopping capture (Granola).
- **States:** idle (no meeting) / detecting / live / paused / processing / quota-warn / blocked.

### 2. Meetings Library  (`/meetings`)  — replaces sessions + trash + detail
- **Job:** browse/search past meetings; open one to read transcript + summary + actions.
- **Reuse:** `SessionsList`, `SessionDetail` (+ playback/echo/margins sub-tabs), `TrashList`,
  `ExportMenu`.
- **Deep-dive (adopt):** global search with filters (speaker/date/language/topic — Fireflies);
  import audio/video files to backfill missed meetings; auto-title from calendar; trash with
  restore; summary templates + **retroactive re-application** (Jamie). Detail view is the home for
  LUM-0053 annotations (comments/highlights/action-items) and LUM-0052 analytics panel.
- **States:** empty (first-run) / list / searching / detail / trash / import-in-progress.

### 3. Speaker Studio  (`/speakers`)  — the differentiator, elevates VoicesLibrary
- **Job:** manage the speaker/voice-profile graph and repair attribution — the correction-trained
  identity made visible.
- **Reuse:** `VoicesLibrary`, the speaker-correction sync (LUM-0025), reconciler.
- **Deep-dive (adopt):** **sound-clip-per-speaker one-click naming** (Jamie — best repair UX);
  "this instance only vs apply everywhere" edits (Fireflies, matches our engine's per-line vs
  whole-label model); voiceprint memory across meetings; confidence queue of low-confidence
  attributions to confirm; cross-device sync status (once LUM-0033 migration lands).
- **States:** empty / profiles grid / repair queue / merge-split / conflict (rare).

### 4. Automations  (`/automations`)  — mostly new
- **Job:** templates, integrations, and rules — the "set it and it happens" surface.
- **New + reuse `ManagedConfigPanel` patterns.**
- **Deep-dive (adopt, phased):** summary **template library + custom** (Granola/Fireflies —
  `summary_custom_template` already exists; surface it here); **auto-capture rules** (All /
  External / Internal / Off — needs calendar, LUM-0035); **template auto-selection per meeting
  type** (tl;dv Automation Criteria); integration destinations (Slack/Notion/CRM — later waves);
  **recurring AI reports** to a destination on a cadence (tl;dv — LUM-0045 phase 2).
- **States:** templates / rules / integrations tabs; each empty→configured.

### 5. Settings  (`/settings`)  — consolidates settings + account + panels
- **Job:** account, plan/usage, capture defaults, language defaults, themes, privacy, cloud sync,
  devices, diagnostics.
- **Reuse:** `SettingsPage`, `AccountProfilePage`, `PlanUsagePanel`, `CloudSyncSettingsPanel`,
  `DevicesSettingsPanel`, `HelpDiagnosticsPanel`, `ManagedConfigPanel`, `FirstRunWizard`.
- **Deep-dive (adopt):** **Theme picker** (midnight/eclipse/daybreak/system — built); default
  **language** (Auto vs manual, LUM-0051); **capture-dial default** + audio-retention (transcript-
  only privacy mode — Jamie/Granola); **consent settings** ("Heads Up" participant notice —
  Granola; consent emails — Fireflies/Fathom, needs LUM-0035); data retention + real deletion
  (avoid Krisp's email-to-delete); training opt-out (LUM-0041).
- **States:** sectioned settings; sign-in gate for cloud sections.

## Cross-cutting
- **Theme:** all surfaces consume `packages/ui` tokens + `data-theme`; no hardcoded colors.
- **Global:** meeting-detection popup + capture/pause widget live above the surface router.
- **Private by default:** every share defaults to private (learn from Granola's public-default
  backlash) — enforced at the sharing layer (LUM-0053/LUM-0033).
- **Empty states are features** (deep-dive edge-case paranoia): each surface ships a designed
  first-run empty state, not a blank panel.

## Build sequence (phases C–F)
- **C — shell + nav + theme wiring:** left rail, five routes, surface scaffolds, global capture
  widget host. Bounded, mostly moving existing pages under new routes. FIRST implementation slice.
- **D — Live Meeting:** meeting-detection popup + capture dial + language chip + notes blend.
- **E — Speaker Studio:** sound-clip naming + repair queue (the differentiator).
- **F — Meetings Library polish + Automations shell + Settings consolidation.**
- Analytics (LUM-0052) and annotations (LUM-0053) slot into the Library detail view in their own
  tickets once the shell exists.

## Decisions (agent, design-review lens, owner delegated)
- **D1 [decided]:** five-surface IA as above; Automations is a new top-level surface (templates +
  rules + integrations belong together, not buried in Settings).
- **D2 [decided]:** re-IA reuses existing components under new routes — NOT a rewrite. The rich
  Live/Sessions/Voices code is kept; the redesign is structure + skin + the deep-dive UX adds.
- **D3 [decided]:** phase C (shell + nav) is the first buildable slice and is bounded/low-risk.

## Status
DONE (design). Gates LUM-0034 phase C build. `/design-shotgun` visual variants deferred — the
component kit + built theme tokens already constrain the visual language; variants add cost without
changing this IA. Next loop turn: implement phase C (nav shell + five routes + surface scaffolds).
