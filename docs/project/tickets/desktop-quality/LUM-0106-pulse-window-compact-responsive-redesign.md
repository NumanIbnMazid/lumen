# LUM-0106 — Pulse window compact responsive redesign

**Status:** Done
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-14
**Updated:** 2026-08-19
**Issue:** #139
**Landed:** commits 81da15e, d372640, 477fe16 (merged to `main`)
**Related:** LUM-0034, LUM-0042, LUM-0098

## Problem

Pulse opens as a large settings-heavy window, its transport controls can be clipped at smaller window
sizes, and disclosure actions reset the owner-resized width to 440 px. This makes it intrusive during
screen sharing and undermines its purpose as a lightweight live-meeting companion.

## Goals

- Make Pulse calm and genuinely small by default while keeping all essential recording actions visible.
- Preserve the user-selected width and adapt cleanly from narrow HUD to expanded live captions.
- Reveal transcript and capture settings progressively without turning Pulse into a miniature main app.
- Retain Lumen themes, reduced-motion behavior, keyboard focus, and live-transcript stability.

## Non-goals

- Redesign the main Session Detail transcript.
- Change transcription, speaker identification, or recording transport semantics.

## User stories

- As a presenter, I want a small live-recording HUD, so that I can monitor Lumen without obscuring shared content.
- As a recorder, I want mute, pause, stop, and minimize to remain reachable at every supported size.
- As a captions user, I want to reveal a readable transcript only when I need it.

## Scope

### In scope

- Pulse default/native dimensions and minimum dimensions.
- Compact transport HUD, responsive labels, progressive details/captions disclosure.
- Width-preserving height changes and responsive transcript layout.
- Automated and native responsive QA.

### Out of scope

- New recording settings or vendor controls.
- Always-on-top/opacity behavior changes.

## Implementation plan

- `apps/desktop/src/windows/Pulse.tsx` — compact HUD hierarchy and disclosure model.
- `apps/desktop/src/windows/PulseTranscriptPanel.tsx` — caption panel chrome alignment.
- `apps/desktop/src/index.css` — Pulse container/responsive rules.
- `apps/desktop/src-tauri/src/ipc/recording.rs` — compact defaults and width-preserving resize.

## Data model / migrations

None.

## Acceptance criteria

- [x] Pulse opens at a compact 380×140 logical pixels (including macOS title-bar safety).
      **Superseded 2026-08-05 by LUM-0196:** Captions now ship expanded, so the first paint is
      380×500 to match. 140 remains the minimum height and the collapsed size.
- [x] Mute, pause/resume, stop/close, and minimize remain visible at the minimum supported width/height.
- [x] Opening details or captions does not reset a manually resized width.
- [x] Details and captions can be independently revealed and hidden with accessible state.
- [x] Captions consume flexible remaining height and remain usable when the window is manually resized.
- [x] All themes and reduced-motion preferences remain supported through `--lumen-*` tokens.

## Verification

- [x] Desktop suite: 581 tests; TypeScript typecheck.
- [x] Biome check for changed TS/TSX/CSS.
- [x] Rust width-preservation regression test and `cargo fmt --check`.
- [x] Browser QA at 320/380 px, short/expanded/captions states; native macOS QA at 380×112
  exposed title-bar clipping and the corrected 380×140 build was rechecked.

## Risks / edge cases

- Native logical/physical size conversion can drift on HiDPI screens; preserve width using Tauri's scale factor.
- Preloaded Pulse first paint must match the compact frontend state to avoid a visible resize jump.
- Alerts may increase compact height; the measured-shell resize path remains active when captions are closed.

## Notes / updates

- 2026-07-14 — Filed from owner feedback. Audit found the default 440×350 full-settings state and
  width-forcing resize command as the primary responsiveness failures.
- 2026-07-14 — Native macOS QA found that Tauri's runtime size includes title-bar space; the 112 px
  browser-perfect floor clipped the disclosure labels natively. Raised the native-safe compact floor to 140 px.
- 2026-07-14 — Implementation complete. At 320 px all four compact controls remain within the viewport;
  380 px restores status/vendor context. Details and captions independently expand, with no overflowing
  buttons. Minimize icon semantics corrected in both expanded chrome and captions-only header.
- 2026-07-14 — Owner follow-up fixed: expanding Details previously replaced the compact HUD with legacy
  full chrome, allowing transport controls to disappear on short windows. The HUD is now invariant and
  pinned above every state; Details reveals only waveform and capture settings. Rechecked at 320 px and
  in combined Details+Captions mode: all four controls stay at the top with zero viewport overflow.
- 2026-07-14 — Second owner follow-up reproduced natively: runtime `set_size` consumes an outer-window
  height while React supplies measured inner-webview height. The macOS 28 px title bar therefore clipped
  the bottom disclosure controls after Details expanded despite correct browser layout. Rust now measures
  the live inner/outer frame delta and adds it on every resize (also covers Windows borders). WKWebView
  reports a zero frame delta for this decorated window, so macOS additionally keeps the observed 28 px
  native-title-bar allowance. Pure regression tests cover measured and platform-minimum conversion. A
  freshly packaged debug app was exercised through compact → Details → Details+Captions plus pause/resume;
  all four transport controls and both disclosure labels remained visible without clipping.

## Status audit — 2026-08-19

- Closed. All six acceptance criteria and all four verification lines are checked, and the three
  implementation commits are ancestors of `main`. The one criterion later revised by LUM-0196
  concerns the first-paint height only; the reported defects — clipped transport controls and a
  reset window width — are fixed on `main`.
