# LUM-0237 — The desktop can be tested without disturbing the person at the keyboard

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1
**Type:** chore
**Owner:** Unassigned
**Created:** 2026-08-21
**Updated:** 2026-09-30
**Issue:** #299
**Related:** LUM-0088 (live-session test harness), LUM-0236 (found in the native lane), LUM-0192,
LUM-0223

## Problem

The owner works on this machine while agents test on it. Today a native interactive replay run
steals the screen twice: launching the replay build fronts a maximized main window
(`tauri.conf.json` sets `"maximized": true` and the app activates normally), and every recording
start calls `set_focus()` in `open_pulse_window`
(`apps/desktop/src-tauri/src/ipc/recording.rs`), invoked automatically by the frontend the moment
`start_recording` succeeds. The owner has asked for testing that runs on their real desktop **in
the background**, because a test that grabs focus interrupts their work.

The recon design for this lane is in
`.plumbline/runs/20260819-vendor-diarization-and-transcript-readability/findings/background-lane.md`.
Verified there: the automation host already holds Accessibility and Screen Recording permissions;
`screencapture -l<windowid>` captures one window without fronting it; AXPress scoped to the replay
pid delivers a button press with no pointer, no keyboard event, and no dependency on focus or
z-order. The only remaining focus thief is the app itself.

## Scope

1. **Change A — a guarded background mode.** When the full isolated-replay tuple is active
   (`LUMEN_TEST_REPLAY=1` + data dir + token + user id, debug builds only) **and**
   `LUMEN_TEST_BACKGROUND=1`:
   - the app sets macOS activation policy `Accessory` at setup, so the process never activates
     itself and shows no Dock icon;
   - the main window is un-maximized, resized small, and parked in a screen corner;
   - `open_pulse_window`, `focus_main_window`, and `show_overlay_window` skip `set_focus()`
     (windows still `show()` so window-id screenshots keep an observation surface).
   Release builds cannot contain the behavior; a watched replay without the new variable keeps
   today's behavior byte for byte.
2. **Automation helpers** under `scripts/agents/native-lane/`: window-id enumeration
   (`winlist.swift`), pid-scoped AXPress (`ax-press.swift`), and window-id screenshot
   (`shot-window.sh`).
3. **Runbook**: a background-variant section in `docs/guides/11-LIVE-DESKTOP-TESTING.md`
   (env, second-API recipe that never uses `dev-cloud.sh`, idle gate, AX mechanics, Accessory
   caveat), and one line in `.plumbline/project/60-surface-testing.md` recording that pid-scoped
   AXPress satisfies the "accessibility-API automation scoped to one process id" rank.

## Out of scope

- The optional auto-start/auto-stop seam (Change B in the design). It becomes in-scope only if
  WKWebView's accessibility tree turns out not to expose the Start button (risk R1).
- Any change to release behavior, permission checks, entitlements, or vendor routing.
- Driving the app by screen coordinates. This lane exists to make that unnecessary.

## Acceptance

1. With the guard tuple + `LUMEN_TEST_BACKGROUND=1`, the replay build shows no Dock icon and the
   main window sits parked in a corner of its own monitor's work area. The app activates **once,
   at launch** — the windowing layer does that programmatically and exposes no switch — and
   never again afterwards; the launch recipe's idle gate covers that single moment. Verified
   live on this machine.
2. Starting a recording in that mode does not change the frontmost app; Pulse appears without
   focus. Stopping a recording does not change the frontmost app either (the stop path invokes
   `focus_main_window` on every run, and the guard there is what prevents the steal).
3. Without `LUMEN_TEST_BACKGROUND=1` (or in any release build), behavior is unchanged.
4. The guard is unit-tested at the values level like the other replay guards.
5. The runbook documents the lane in the same change that lands the code.

## Verification

- `cargo test --bin lumen -- --test-threads=1` (guard tests included)
- Live: one background replay run at HEAD driven end to end (launch → AXPress Start → fixture →
  AXPress Stop → saved meeting) with the frontmost app measured unchanged across the run.

## Notes

- 2026-08-21 — Opened from the owner's /goal request for background testing. Capabilities
  selected for this unit: the run's recon findings file (design), direct implementation in the
  main session (small, precisely located diff), independent reviewer before push per
  `.plumbline/core/70-verification.md`. Created together with issue #299 and the board item, per
  `.rules/PROCESS.md` §2.
- 2026-08-21 — **Every acceptance criterion verified live.** The lane ran a complete session on
  the owner's desktop while they worked: idle-gated launch (the gate refused once while the
  machine was active, launched on quiet), main window parked 960×640 in its own monitor's
  corner, first-run wizard driven by AXPress (Continue → Claim trial & refresh plan → Finish
  setup), Start recording, managed Soniox captions flowing, Stop, saved meeting opened, tabs
  navigated — and the frontmost application read `Terminal` before, during, and after every
  step. Observation was window-id screenshots only. The presser grew three review-driven
  refinements during the run: exact-both disambiguation (two buttons legitimately share the
  "Start recording" label), tab/link roles (web tab bars surface as radio buttons), and a
  retry loop for WebKit's lazily-exposed Pulse tree. The lane immediately paid for itself
  twice: it found LUM-0238 (a billing-window bug that had been silently eating admin bonus
  grants) and the LUM-0192 sole-voice promotion gap, both fixed and live-verified through this
  same lane in one session.
- 2026-08-21 — Independent review returned "request changes" with 8 should-fixes and 5 nits; all
  applied. The substantive ones: (1) tao activates the app programmatically once at launch and
  Accessory policy cannot prevent it — the contract, acceptance, and runbook now say "once at
  launch, then never again" instead of "never"; (2) `focus_main_window` is reached on every stop
  via the frontend's `recording-stopped` handler, so its guard is load-bearing, not defensive —
  comment corrected; (3) the guard conjunction (opt-in means nothing without the replay tuple)
  is now tested directly (`background_mode_is_inert_without_the_replay_tuple`); (4) the parked
  window is positioned in its own monitor's work area (global-origin math would have parked it
  on the display the owner is using); (5–8) ax-press refuses to press over a capped tree, sets
  an AX messaging timeout, dump prints `AXWebArea`; winlist reads CGFloat bounds; shot-window
  validates the id is numeric; runbook commands carry the `swift` prefix and document that
  Pulse orders above other windows without focus and that the "Open Recording Window"
  affordance is misleading in this lane. Review verified clean: guard composition, release
  unreachability, and byte-equivalent behavior when the mode is off.

2026-09-30 — Fronting the background instance by pid moved from System Events to Accessibility
(`scripts/agents/native-lane/front-pid.swift`: `who` prints the frontmost pid, `front <pid>` fronts one
through the target's own accessibility element). Measured on this host: `osascript … System Events …
set frontmost` needs an Automation grant the terminal does not hold, so it waited two minutes, failed
with -1712, and may have flashed a consent prompt. A fully covered window also stops painting in
WKWebView (its fade-in never runs), so window-id screenshots came out blank while the accessibility
tree showed every control; fronting the replay pid while the Mac was idle, then restoring the
previous front pid, fixed that. Runbook Part III §1 and Part IV §3 updated.

2026-09-30 — PR #465 landed on main as commit 421b105e (recorded local-verification protocol;
the owner's authorization is quoted on the PR): `scripts/agents/native-lane/front-pid.swift` and
runbook Part III §1 / Part IV §3 now front the background replay app by its process id through
Accessibility, only after ten idle minutes and a check that each pid still names the intended app,
and restore the previous app afterwards. The rest of this ticket stays open.
