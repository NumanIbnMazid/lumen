# Mobile, tablet, iOS & Android strategy (LUM-0036)

**Date:** 2026-07-25 · **Status:** Proposed (In Review) · **Owner ticket:** LUM-0036

## Decision in one paragraph

Mobile ships as a **companion first, recorder second — never a parity port**. Phase M1 is a
read/act companion (library, recaps, action items, annotations, live-session monitor) with **zero
new capture code**; phase M2 adds **in-person (mic-only) recording**; meeting-app audio capture on
mobile is **permanently out of scope** because iOS/Android forbid capturing other apps' calls —
that's the desktop's job, and pretending otherwise would break Lumen's honesty wedge. Framework:
**Tauri 2 mobile** (stable since 2024, production-functional on the 2.11 line in mid-2026) so the
existing Rust core (sync, contracts mirror, crypto, eventually the speaker engine) and the React
frontend are reused rather than rewritten; React Native/Flutter would fork the stack and native
Swift/Kotlin would triple it. Revisit only if Tauri mobile's WebView audio/battery behavior fails
the M2 spike.

## Companion (M1) vs recording (M2) scope

| Phase | In | Out |
|---|---|---|
| **M1 companion** | Sign-in, library, session detail (transcript/recap/notes), cross-meeting open-action list (`/sync/annotations?kind=action&openOnly=1`, LUM-0053), annotation create/resolve, live-session *status* view, push notification on recap-ready | Any audio capture; offline-first editing beyond notes |
| **M2 in-person recorder** | Foreground mic recording (meetings you're physically in), upload → existing batch pipeline, on-device pause/mark | Meeting-app/call capture (OS-forbidden), live captions on device |
| **Never (mobile)** | — | System-audio/call capture of other apps; bot-join workarounds |

Tablet = the same app with the desktop-grade responsive layouts (the LUM-0034 theme system already
targets responsive breakpoints); no separate track.

## OS recording limitations (the honest constraints)

- **iOS**: no API captures another app's audio or calls (no loopback, no call taps). Mic capture
  needs foreground start + background-audio mode to continue; screen/system capture via
  ReplayKit/Broadcast extensions captures *this device's screen session*, not Zoom's call audio,
  and is unfit for Lumen's wedge. ⇒ mic-only, in-person use case.
- **Android**: `AudioPlaybackCapture` explicitly excludes voice-call streams and apps can opt out
  (meeting apps do); call-recording APIs are restricted/regional. Foreground service + mic is the
  only reliable path. ⇒ same mic-only scope.
- Consequence for product copy: mobile records *the room you're in*; desktop records *the meeting
  on your machine*. This split is a feature, not an apology.

## Shared contracts / packages needed now (so mobile stays cheap later)

Already in place (keep treating as the contract of record):
- `packages/shared-contracts` — all sync/control-plane shapes (mobile consumes as-is; the
  annotation backbone from LUM-0053 is mobile-ready).
- Turso content plane + OCC sync (LUM-0058 family) — device-agnostic by design; a phone is just
  another `device` row with `last_seen_at` heartbeats (tombstone purge policy already accounts
  for it).
- Signed entitlement/config snapshots — platform-neutral.

Do now (cheap, prevents rework):
1. Keep new desktop features contracts-first (the LUM-0053 pattern) — no IPC-only shapes for
   anything mobile will need.
2. Session diagnostics should record `platform` alongside device rows (one column, additive).
3. Voiceprint sync stays behind LUM-0057's gate — M2 audio uploads must not silently create a
   second biometric path.

## Sequencing guard (non-goal enforced)

No mobile build starts before the desktop/cloud core is stable (ticket non-goal). Trigger for M1:
desktop redesign shipped + sync redesign flags fully on. M2 requires an M1-shipped base plus a
one-week Tauri-mobile audio spike (mic capture quality, background persistence, battery) — if the
spike fails, M2 re-evaluates native capture shells around the shared Rust core, not a full rewrite.

## Verification plan

- M1: contract-parity tests already cover the consumed endpoints; add a mobile-viewport Playwright
  pass over the responsive layouts before store submission.
- M2 spike exit-criteria: 30-min continuous background mic capture on mid-range hardware without
  OS kill; upload resumes across network loss; battery burn documented.

### Sources

- [Tauri 2.0 stable](https://v2.tauri.app/blog/tauri-20/) · [Tauri mobile state 2026](https://makerstack.co/reviews/tauri-review/) · [Wikipedia: Tauri](https://en.wikipedia.org/wiki/Tauri_(software_framework))
- [Android AudioPlaybackCapture excludes voice calls](https://developer.android.com/media/platform/av-capture) · [AVCaptureDevice mic modes](https://developer.apple.com/documentation/avfoundation/avcapturedevice)
