# LUM-0097 — Live-recording flow: residual bug-hunt findings

**Status:** In Progress — #1/#2 (Med) fixed iter 29; #3/#5 (Low) fixed iter 31; #4 DEFERRED (needs a backend `live-captions-resumed` event — the Rust side only emits `live-captions-blocked`, so a frontend-only clear-on-recovery isn't possible)
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-12
**Issue:** #214
**Related:** loopdriver iter 28 live-recording bug-hunt. The two most severe findings (dropped
`recording-stopped` → stuck "Stopping…", and `start()` re-entrancy → double `start_recording`) were fixed
in commit `98afc0d` with tests. These are the residual, lower-severity findings.
Files: `hooks/useRecording.ts`, `components/TranscriptOverlay.tsx`, `components/RecordingInputControls.tsx`.

## Findings (verified by code trace; not yet fixed)

### 1. [Med] ✅ FIXED (iter 29) — `TranscriptOverlay` force-scrolled to the bottom on every caption — can't read scroll-back
`components/TranscriptOverlay.tsx` — `atBottomRef = useRef(true)` is NEVER updated (the scroll container has
no `onScroll`/`onWheel`), and it passes `isLiveTailFollowMode` hard-coded `true` into
`LiveTranscriptCaptionCore`. So the live-tail follow fires unconditionally: scrolling up to re-read an
earlier line yanks the view back to the bottom on the next partial/final. **Fix:** wire an `onScroll`
handler that maintains `atBottomRef` from `distanceFromBottom(el)`, matching `LiveTranscript`'s
`handleScroll`/`handleWheel`.

### 2. [Low-Med] ✅ FIXED (iter 29) — Idle UI never reconciled to a truly-active backend recording
`hooks/useRecording.ts` — the only `idle→recording` reconciliation is the one-shot `is_recording_active`
check in `startGlobalListeners`; the `meetingIdPollTimer` only runs when status is `recording`/`paused`. If
the store believes `idle` while the backend is actually recording (e.g. `start()` hit the `already
recording` branch but `is_recording_active` transiently returned false / `get_active_meeting_id` was null,
so it `return`ed leaving `idle`), nothing periodically corrects it. **Fix:** run the
`is_recording_active`/`get_active_meeting_id` reconciliation on a slow interval even from `idle`, or don't
early-return from the `already recording` branch without resolving a definitive state.

### 3. [Low] ✅ FIXED (iter 31) — `pause()` optimistic state could flicker back to "Recording" for one heartbeat
`hooks/useRecording.ts` — `pause()` optimistically sets `'paused'`, but a `recording-state` heartbeat
emitted just before Rust registered the pause arrives with `isPaused:false` and flips it back to
`'recording'` until the next heartbeat. **Fix:** ignore heartbeat-derived transitions within a short grace
window after an explicit pause/resume.

### 4. [Low] DEFERRED (needs backend event) — Quota banner has no resume/clear path
`hooks/useRecording.ts` — `live-captions-blocked` sets `liveCaptionsWarning` but there is no
`live-captions-resumed` listener; the banner only clears on `start()`, `recording-stopped`, or manual
dismiss. If live captions recover mid-session the "paused" banner lingers. **Fix:** clear on a recovery
event (or re-check) when captions resume.

### 5. [Low] ✅ FIXED (iter 31) — Audio-device list fetched once, never refreshed
`components/RecordingInputControls.tsx` — `list_audio_input_devices` runs once on mount, no re-fetch on
focus/device-change. A hot-plugged mic won't appear until reload; a saved `settings.micDevice` that has
since disappeared renders a blank `<select>` value with no notice. **Fix:** re-fetch on window focus / a
device-change event; flag a saved-but-missing device.

## Acceptance
- [ ] #1 (overlay scroll-back) fixed; #2–#5 fixed or explicitly deferred.

## Verification
- #1: open the live-captions overlay, scroll up while the speaker talks — the view must stay put.
