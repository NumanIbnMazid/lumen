# LUM-0270 — A meeting records with the microphone only, and Lumen never says so

**Status:** In Review — landed on main; the native click-through is still outstanding
**Track:** desktop-quality
**Priority:** P0
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-09-01
**Updated:** 2026-09-02 (merged in PR #352)
**Issue:** #351
**Landed:** commit 08243de9
**Related:** LUM-0174 (an error during a recording is never a detail), LUM-0248
(a network blip ends transcription for the whole meeting), LUM-0257 (a vendor at
its limit)

## Problem

Owner report, 2026-09-01: a live session was recorded and **live transcription
did not work**.

It is worse than "did not work". Lumen recorded for 39 minutes, produced **six
transcript rows**, and never once said anything was wrong. The session looked
normal the whole time: the record button was red, the timer counted up, the
captions pane sat on its optimistic "Listening…" state, and the "Capture system
audio" checkbox in both Settings and Pulse stayed ticked.

Lumen knew the exact cause from the first second and kept it to itself.

## What actually happened

From the desktop log for that session, in order:

1. Recording starts. System audio capture fails immediately:
   `system audio capture failed: macOS Screen Recording permission not granted`.
   Lumen logs a warning and records anyway — **microphone only**.
2. About 50 seconds of activity: a handful of rows, three speaker clusters.
   That is the owner's own voice, the only thing the microphone could hear.
3. **38 minutes of complete silence in the pipeline.** No partials, no finals,
   no embeddings. Everyone else in the meeting was audible in the room and
   inaudible to Lumen, because their voices arrive as system audio.
4. Near the end, the owner tries to fix it from the UI — the log records a
   `(live toggle)` attempt, meaning the "Capture system audio" checkbox was
   switched during the session. It failed with the same permission error.
   **The checkbox went on staying ticked and nothing was shown.**
5. Stop. 120 vendor tokens for 39 minutes.
6. Three short test recordings follow, all producing zero rows, each ending in
   `no transcript lines were produced`.

The permission itself is the owner's to grant — that part is macOS, not a
defect. **Every other step is ours.**

## Cause

The detection is already correct and already precise. `audio/system.rs`
preflights the permission and returns a specific, actionable sentence naming the
exact System Settings pane. `start_recording` returns it as
`system_audio_warning`; `set_capture_system_audio_live` returns it as
`SystemAudioLiveStatus.system_audio_warning`. `useRecording.ts` carries it into
React state, keeps it in the stable-state projection so it survives the 10 Hz
ticker, and even exports a `dismissSystemAudioWarning` action for it.

Then nothing. **No component reads `systemAudioWarning`.** No component calls
`dismissSystemAudioWarning`. Grep the entire `apps/desktop/src` tree and the
only hits outside the hook itself are test fixtures and the browser mock.

The two live toggles are the same failure a second time. Both
`RecordingInputControls.patch` and `Pulse.setCaptureSystemAudio` invoke
`set_capture_system_audio_live` typed as `<void>` and **discard the returned
status**, so a refused toggle looks exactly like a successful one and the
checkbox keeps claiming a capture that is not happening.

`check_screen_recording_permission` is registered as a Tauri command and has a
doc comment saying it exists "for the Settings UI to proactively guide the
user". The Settings UI has never called it.

So the whole chain was built and wired to a dead end. This is not a missing
mechanism; it is a mechanism nobody plugged in.

## Scope

- Show `systemAudioWarning` wherever a live session is visible: the Pulse
  overlay and the main window's live-captions region.
- Make the live toggle honest: read the status
  `set_capture_system_audio_live` returns, revert the checkbox when the OS
  refused, and show why.
- Preflight the permission when "Capture system audio" is switched on outside a
  recording, so the truth arrives before the meeting rather than after it.
- Offer the one action that helps: a button that calls
  `request_screen_recording_permission`, which opens the correct System Settings
  pane, plus the restart note macOS requires.

## Out of scope

- Granting the permission, or anything that tries to work around it.
- Windows and Linux, where system audio needs no per-app permission and the
  preflight is a constant `true`.
- The batch fallback returning HTTP 500 on those three short recordings. It is
  real, it is separately reproducible, and it is a server-side defect in a
  different codebase area — it gets its own ticket rather than being smuggled
  into this one.
- Any change to detection, wording of the backend reason string, or the audio
  pipeline itself. All of that already works.

## Acceptance criteria

1. Starting a recording while Screen Recording permission is missing shows the
   warning in the live UI, naming the consequence in the user's terms — other
   people in the meeting will not be transcribed.
2. The warning offers an action that opens the macOS permission pane, and says
   a restart is needed after granting.
3. Switching "Capture system audio" on during a recording, when the OS refuses,
   shows the warning immediately instead of looking like it worked. The stored
   preference stays on — see the note below on why it is not reverted.
4. Switching it on outside a recording preflights the permission and warns
   before the meeting starts.
5. Dismissing the warning hides it for that session only and never suppresses
   it for the next recording.
6. When permission is granted, none of the above appears — no new noise on the
   healthy path.
7. Non-macOS builds are unchanged.

## Verification

- Unit tests at the narrowest layer for each rule above, including the revert
  and the dismiss-scope rule.
- Desktop TypeScript suite and typecheck green.
- `cargo build` and the Rust suite green (no backend behavior change expected).
- Both themes checked for the new banner, including its hover/focus states.

## Decision: the preference is not reverted on refusal

The first draft of criterion 3 said a refused toggle should untick the box. That
is wrong, and building it made the reason obvious.

`captureSystemAudio` is a *desire* — "capture system audio whenever the OS lets
me" — and it is what makes the next recording try again. Switching it off on
refusal would mean that after the reader granted the permission and relaunched,
Lumen would still record their microphone alone, because we had quietly turned
the feature off behind them. That is the same silent failure a second time, and
harder to find than the first.

So the preference stays, and the banner carries the truth: the box says what
Lumen will do when it can, the banner says what is happening now and why.

## Update — 2026-09-01: what was built, and what it is measured against

Nothing in the backend changed. The detection, the reason string, the two IPC
commands, and the `system-audio-live-changed` event were all already correct.
The whole fix is connecting them to something a person can see.

- **`SystemAudioNotice`** (new) — the banner. It leads with the consequence
  ("Only your microphone is being recorded. Other people in this meeting will
  not be transcribed") and carries the backend's own sentence underneath as the
  detail, because that is the one naming the pane to open. "Open System
  Settings" calls `request_screen_recording_permission`; the relaunch hint
  appears only after that button is pressed.
- **Pulse** — renders it beside the existing plan notice, under the same
  LUM-0174 rule that an error during a recording is never a detail. Its
  system-audio toggle no longer invokes `set_capture_system_audio_live` as
  `<void>` and discards the answer.
- **Main window** — renders it in the live-captions section, deliberately
  *outside* the disclosure. The captions panel is empty because of this; hiding
  the explanation behind the same collapse that hides the symptom is how a
  39-minute mic-only recording went unnoticed. The section's existing `<output>`
  live region announces it too.
- **Sidebar settings** — ticking "Capture system audio" outside a recording now
  calls `check_screen_recording_permission`, the command that has said in its
  own doc comment since before this control shipped that it exists "for the
  Settings UI to proactively guide the user", and that the Settings UI had never
  called.

### Verified here

- 16 new tests across `SystemAudioNotice`, `HomeLiveCaptions`, and the sidebar
  control, covering every criterion above including the healthy path staying
  silent and the preference surviving a refusal.
- Desktop vitest: **1771 passed, 0 failed**, 76 skipped.
- `pnpm --filter @lumen/desktop typecheck` clean; biome clean on every changed
  file.

### Not verified here, and it is the same gap LUM-0266 named

A native click-through on a machine where the permission is actually missing.
The browser lane cannot revoke a macOS TCC grant, so it can prove the banner
renders from the state but not that the state arrives from a real refusal. The
log from the reported session is the evidence that it does — the backend wrote
the exact reason string four separate times, including once for the mid-session
toggle.
