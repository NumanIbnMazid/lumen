# LUM-0098 — In-browser live-session simulator + live UI/UX flaw pass

**Status:** In Progress — simulator landed + first flaw fixed (iter 33); harness reusable for all live-UI QA
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-12
**Related:** LUM-0042 (design-QA harness / dev browser mock), LUM-0088 (live vendor harness — owner-blocked
on auth), LUM-0097 (live-recording bug-hunt), `lib/devBrowserMock.ts`, `pages/SessionDetail.tsx`

## Why

Live streaming behaviour (partials→finals, speaker turns, scroll-follow, active-speaker, the live header)
is invisible to unit tests and to the static design-QA mock (whose events were inert). A true live-vendor
session needs owner-gated auth (LUM-0088). This adds a **synthetic** live-session simulator so the real
live UI can be exercised in a plain browser — no Tauri build, no vendor keys, no auth — DEV-guarded exactly
like the rest of the mock.

## What landed (iter 33)

**1. Live-session simulator in `lib/devBrowserMock.ts` (DEV-only).**
The mock's `transformCallback` now stores each listener at `window._<id>` (mirroring real Tauri core) and
`plugin:event|listen` records the event→handler map, turning the previously-inert mock into a real event
bus. `start_recording` streams a scripted **12-speaker** conversation — `recording-state` heartbeats +
growing `transcript-partial` → `transcript-segment` finals with rotating speakers; `stop/pause/resume` and
`is_recording_active`/`get_active_meeting_id` reflect sim state; `get_meeting`/`get_transcript_segments`
return a coherent LIVE meeting for the sim id. Console handle `__lumenLiveSim.start()/.stop()`.
Verified in-browser: the live transcript streams partials→finals, speaker turns render with distinct
colours, the "New captions below" scroll-follow pill works, at 12-speaker scale.

**2. Flaw found + fixed — live session header had no elapsed timer.**
`SessionDetail`'s overview bar rendered unconditionally, so during a LIVE session it showed
`Recorded <date>` + a stale/absent `Length` (the persisted `durationMs` is null until the recording
finalises) — no ticking timer despite `useRecording().elapsedMs` being available. Fix: during live show
`Started <date>` + an **`Elapsed` timer** (live accent colour) isolated in a small `LiveElapsed` memo
component so only it re-renders at the ~10 Hz heartbeat, not the whole page. Verified live (STARTED / ELAPSED
0:03, ticking; timestamps aligned).

## Acceptance
- [x] Live UI exercisable in a plain browser via a synthetic streaming session.
- [x] At least one real live UI/UX flaw found + fixed with the harness (elapsed timer).
- [ ] Follow-up live-UI passes (active-speaker pulse, long-name/overflow, partial-tail flicker, RTL) as time allows.

## Notes
- Synthetic only — never a substitute for the owner-gated live-vendor DER verification (LUM-0088/0090).
- The offline 12-speaker DER correctness verification is LUM-0091 / `docs/audits/speaker-diarization-12speaker-verification-2026-07-12.md`.
