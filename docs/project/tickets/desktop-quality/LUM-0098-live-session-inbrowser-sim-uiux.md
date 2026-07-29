# LUM-0098 — In-browser live-session simulator + live UI/UX flaw pass

**Status:** In Progress — simulator landed; live-vendor visual stability pass underway
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-12
**Issue:** #215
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
- [x] Pulse identifies Soniox (and all known live vendors) instead of showing an em dash.
- [ ] Follow-up live-UI passes (active-speaker pulse, long-name/overflow, partial-tail flicker, RTL) as time allows.

## Fresh owner-session UI regression — 2026-07-14

The live transcript header is variable-height in three independent ways: the entire section mounts
only when the filtered speaker list is non-empty, compact mode conditionally inserts “Assign or name
speakers below”, and the active-speaker chip disappears while a hypothesis is provisional. Speaker
heals also insert an animated text badge into the row's flex header, which can rewrap the row. These
state transitions explain the reported full-page flicker. The correction in progress keeps a fixed
live speaker rail, removes instructional copy from compact mode, and makes the correction affordance
layout-neutral.

Browser measurement after the correction held the live header at exactly 38 px and
the transcript top at 339 px while new rows arrived. Toggling the correction marker
from hidden to visible kept its row at 62.40625 px, its metadata lane at 20 px, and
its reserved marker slot at 16 px; only opacity changed. The compact instructional
copy is absent, eliminating the speaker-rail mount/unmount layout shift.

## Live-vendor visual pass (2026-07-14)

- Real Soniox replay exposed a Pulse header regression: the active backend rendered as `—` because Pulse
  maintained a stale three-vendor switch. Pulse now uses the shared `vendorLabel` mapping already covered
  by the Soniox vendor-indicator regression test, preventing the two surfaces from drifting again.
- The same replay exposed a partial-tail jump: after a Soniox final flush, relay partials omitted token
  timing and Pulse rendered the new tail at `00:00` even 51 seconds into the meeting. Normalized partial
  frames now carry provisional `startMs`/`endMs`; both relay and BYOK Soniox paths resolve partial speaker
  chrome from the local acoustic timeline in local-first mode instead of creating vendor-label identities.
- Caption rendering already isolates high-frequency partial text into an imperative text-span patch and
  keeps session-sticky speaker numbering. Assigned-name refreshes use a narrow speaker fingerprint rather
  than rebuilding the transcript at partial cadence. This is the intended no-jump/no-name-flicker path and
  remains in the live fixture QA checklist.
- A reused Pulse webview could retain the previous recording's event meeting id while the recording
  singleton already held the new id. The sticky-numbering hook then appended new voices after the old
  session, visibly starting a fresh meeting at Speaker 3–6. Pulse now prefers the authoritative active
  recording id, clears its event hint on stop, and has a focused resolver regression test. Rebuilt
  Speechmatics replay starts cleanly at Speaker 1 and finishes Speaker 1/2/3.
- Low-evidence first-speech fragments now render as **Identifying…** and are excluded from speaker chips
  and counts until confirmed. This removes the most damaging visual false positive without guessing a
  previous speaker or deleting evidence. Native Soniox and Speechmatics screenshots showed stable vendor
  labels, monotonic timestamps, no `00:00` reset, and no numbered-label flicker after the fixes.
- Remaining visual acceptance: inspect the rebuilt native Pulse with long names, rapid speaker turns,
  partial-to-final boundaries, manual scroll-away/rejoin, pause/resume, and both vendor routes.

## Notes
- 2026-07-14 — **Owner YouTube replay regression (in progress).** Native
  Speechmatics session `a7125ad6-8101-461c-9f81-ff8a3760ce31` reproduced three
  coupled UI defects on `lBVtvOpU80Q`: merged-away acoustic hypotheses occupied
  sticky numbering slots (the second surviving voice rendered as Speaker 4),
  null-speaker finals became permanent `Identifying…` rows once they were no
  longer the tail, and live speaker-map churn invalidated transcript row
  callbacks more often than visible labels changed. Red regressions now cover
  numbering-hole compaction and historical unresolved-turn healing; native
  replay verification remains required before review.
- 2026-07-14 — **Owner YouTube replay regression verified.** Rebuilt native
  Speechmatics session `5e7ae813-0417-4e76-96f0-d4e39b7c3726` rendered the
  second voice at 01:09 as Speaker 2 (not Speaker 4), left no historical
  `Identifying…` rows, and kept existing row identities stable while text grew.
  The saved Transcript projection collapsed 9 raw/null-fragment rows to 6
  readable turns. Identical Soniox transport session
  `96584ecf-ef38-49b4-bf34-cc243734ebd7` also exercised the stable rendering
  path through 134.7 s. A final rebuilt Soniox smoke
  `54e9d897-1fa2-4773-a28c-6f7256971489` rendered the opening warm-up split as
  one continuous Speaker 1 row and saved one person. Frontend suite: 580/580;
  live-buffer suite: 24/24.
- 2026-07-14 — Speechmatics word-final UX root cause and fix. A 115.7 s owner
  session produced 209 word-level finals (143 shorter than eight characters),
  which the punctuation-based renderer expanded into 41 visual rows; the same
  data needs about 16 bounded speaker-turn rows. Live grouping now splits only
  on confirmed speaker changes, real pauses over 1.5 s, or a 360-character
  safety bound. The newest committed turn remains in one stable tail lane while
  partials grow, stale untimed speaker echoes are ignored, and a trailing
  `Identifying…` word-final is visually coalesced until attribution is
  confirmed. Focused transcript/tail/scroll coverage is 66/66 green.
- 2026-07-14 — Rebuilt native Speechmatics replay with the labelled
  VoxConverse `cqfmj.wav` fixture rendered the opening 49 seconds as two
  readable QA Speaker X/Y blocks instead of punctuation/word rows. The replay
  also exposed and drove the provisional-final/stale-echo cases above. Final
  persisted run `2a384e23-f671-422f-b9db-431c48d18134` contained 226 word
  finals, 2.42 s mean / 3.56 s max final arrival, and 2/4 confirmed speakers;
  UI stability improved, while brief/overlapped-speaker recall remains a
  separate P0 release gap.
- 2026-07-14 — Final rebuilt acceptance replay covered the exact null-speaker
  final shape that renders as `Identifying…`. At 00:58 the UI held two stable
  QA Speaker X/Y blocks with no temporary third line; at 01:17 it showed a
  legitimate third block only after a real >1.5 s same-speaker pause, labelled
  QA Speaker Y immediately. The prior provisional line appeared/disappeared at
  00:45–01:09 on the same fixture, so this is a direct before/after native
  verification rather than a synthetic-only assertion.
- 2026-07-14 — Native Soniox replay proved the remaining line jump: a committed
  00:22 row rendered, then vanished when a later partial continued it. The tail
  resolver intentionally hid punctuation-incomplete finals and moved their text
  into the mutable tail. Finals are now append-only; a cumulative partial strips
  the committed prefix and renders only its uncommitted suffix. A different
  speaker partial likewise appends without removing the previous row. Focused
  transcript/tail/scroll suites: 51/51 green; desktop TypeScript check passed.
- 2026-07-14 — Live-caption UX hardening: provisional `Identifying…` hypotheses
  no longer reserve sticky Speaker N numbers, fixing the unused initial
  `Speaker 1` / first confirmed voice becoming `Speaker 2` failure. A tail row
  that receives a speaker identity now updates its label in place; speaker-id
  resolution is excluded from the scroll-follow key, preventing a needless
  jump-to-bottom. Regression coverage: 45 focused frontend tests and desktop
  TypeScript check passed. Native Soniox replay confirms unresolved short audio
  remains visible but honest, rather than inventing a speaker.
- 2026-07-14 — Rebuilt native verification passed on both dashboard routes with
  the same expert-labelled four-speaker fixture. Soniox retained its committed
  history while later partials advanced. Speechmatics retained the 00:00–00:47
  rows across the next transition and merged provisional suffix text into the
  final without moving earlier rows. An exhausted suffix-only partial can no
  longer leave an empty row: the tail wrapper is removed from layout and the
  accessibility tree until genuinely new text arrives. The 84.7 s Speechmatics
  run persisted 167 word finals at 2.96 s mean / 4.13 s max final arrival and
  still confirmed only 2/4 speakers; visual stability passed, accuracy remains
  a separate P0.
- Synthetic only — never a substitute for the owner-gated live-vendor DER verification (LUM-0088/0090).
- Reproducible native runbook and A/B evidence: `docs/project/testing/live-vendor-verification-2026-07-14.md`.
- The offline 12-speaker DER correctness verification is LUM-0091 / `docs/audits/speaker-diarization-12speaker-verification-2026-07-12.md`.
