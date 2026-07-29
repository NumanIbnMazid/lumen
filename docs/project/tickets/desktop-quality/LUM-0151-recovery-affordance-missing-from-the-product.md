# LUM-0151 — Transcript recovery is implemented in Rust and unreachable from the product

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #192
**Related:** LUM-0090, LUM-0144, LUM-0148, LUM-0152

## Problem

`ipc/recovery.rs` shipped the whole recovery path — `retranscribe_meeting`
(`recovery.rs:211`) and `meeting_recovery_status` (`recovery.rs:129`), both
registered in `main.rs:664-665` — with **zero frontend callers**.

```
grep -rn "retranscribe" apps/desktop/src                     -> no matches
grep -rn "meeting_recovery_status|meetingRecoveryStatus" ...  -> no matches
```

Every occurrence in the repo is inside `src-tauri`. Confirmed live, which is the
part that matters: on a real session with **audio on disk and zero transcript**,
a QA pass walked the entire session surface as a user — Recap, Transcript, Notes,
Audio Playback, Video Playback, Export, AI Assistant, Rename, Move to Trash — and
**no control anywhere reaches the recovery command**.

The user impact is the whole point of the fix mandate's item 5: the owner has
three real recordings whose audio is intact on disk (05c73275 = 3.5 MB,
10b75402 = 4.1 MB, 17ed5fae = 308 KB) and the product offers him no way to turn
any of them back into a transcript. What he sees instead is a bare
"No transcript available" with no reason and no next action.

This is the recurring shape in this project — a backend fix marked done while the
user-facing half does not exist — and is the same class as LUM-0147.

## Fix

Frontend only; no Rust change required, the IPC contract was already good.

- `apps/desktop/src/lib/meetingRecovery.ts` — pure, hook-free decision and wording
  layer (`recoveryOffer`, `recoveryBlockedDetail`, `formatAudioSize`), mirroring
  the `captureProgress.ts` split so the state machine is testable without Tauri.
- `apps/desktop/src/components/SessionRecoveryAction.tsx` — the control. Owns its
  status fetch and lifecycle listeners; the recovery run reuses the ordinary
  summary lifecycle (`summarization-started` / `summary-complete` /
  `summary-error`), so `SessionRecapTab` lights up unchanged.
- `apps/desktop/src/components/LiveTranscript.tsx` — rendered in the previously
  bare "No transcript available" empty state.

Honesty rules encoded in the pure layer, in priority order:

1. Never offer an action that cannot succeed — `canRecover` false ⇒ explain instead.
2. Never conflate "no audio was ever saved" with "the audio is gone"; those are
   different situations with different remedies.
3. A **reprocess** (session already has lines) is never the default, always
   requires confirmation, and always states that it replaces N lines and spends
   plan transcription. A **recovery** (0 segments) needs neither.
4. An unrecognised backend `blockedCode` degrades to an admission, never to silence.

## Acceptance criteria

- [x] A zero-transcript session with audio on disk offers a recovery control.
- [x] The control takes the no-confirmation `recovery` path at 0 segments and the
      confirmed `reprocess` path at >=1, stating what it replaces.
- [x] Blocked reasons are explained rather than silently hiding the control.
- [x] `vitest --project desktop` green (917 passed / 0 failed); `pnpm typecheck`
      14/14; `biome check` clean.
- [ ] **Verified in the running desktop app on a real zero-transcript session,
      with a window-id screenshot.** Not yet done — this is the criterion that
      counts and it is NOT met.
- [ ] The exact user-visible string when a recovery is refused (e.g.
      `subscription_inactive`) names that reason rather than a generic failure.

## Notes

`apps/desktop/src/tokenReferences.test.ts` (LUM-0042) rejects any `var(--lumen-*)`
that is not a declared token and any `var(--token, <colour literal>)` fallback.
There is no `--lumen-accent` or `--lumen-accent-contrast`; the primary-button idiom
is the accent gradient — see `CloudSyncSettingsPanel.tsx:331-344`.

- 2026-07-29 (session 6) — **✅ THE END-TO-END CRITERION IS CLOSED.** Verified in the running
  Tauri app, driven as a user, against the real Speechmatics API. A zero-transcript session was
  manufactured deliberately (session `190f9ff6`, `status=done`, `declared_language=auto`,
  **0 segments**, 8,791,752-byte encrypted recording on disk) and then recovered by pressing
  **"Transcribe from saved audio"**. It went from 0 segments to real text — *"And um, uh, the
  anti abuse stage, which only currently has one group which is called anti abuse…"* — rendered
  on the Transcript tab with the header updating to `SPEAKERS 1` / `1 line`. Screenshot
  `<scratch>/w11/shots/18-transcript-tab.png`; full run in
  `docs/project/handoffs/session6/W11-live-e2e.md`.

  This closes the criterion that LUM-0151, LUM-0153 and LUM-0158 all shared and none had met.
  It depended on LUM-0153's fix holding end to end, which it does (vendor returned
  `201 {"id":"xsffs87a97"}` for a `config` sent as a form field, not a file part).

  **Status stays In Progress**: nothing is committed, so there is no `Landed:` SHA and
  LUM-0147 makes In Review unfalsifiable without one.

  **Correction to a recorded lever, worth carrying:** session 5's method for manufacturing a
  zero-transcript session — pointing `LUMEN_RELAY_WSS_URL` at a dead port — **does not work**.
  The desktop does not reach the vendor through the relay on this path; it calls
  `POST /session/token` on the API and then connects to Speechmatics **directly**, so the
  "dead relay" session still produced 26 live segments. The working lever is to stop the QA
  **API**, which makes `/session/token` fail so live captions never start while the local
  recorder keeps writing audio to disk.

- 2026-07-29 (session 6) — **Two defects found while verifying this, both filed separately.**
  (1) A vendor *connection* failure is misclassified as `no_speech_detected`: the app log holds
  the truth (`session token request failed`) but the UI told the user Lumen "processed the audio
  and found nothing" and to check their microphone — both false, and the Pulse window had been
  showing "Sound is coming through" throughout. Correct copy already exists and appeared later
  on the same screen, so this is a classifier bug, not missing copy. (2) The capture-failure
  banner is **not cleared after a successful recovery** — it still claimed the session "never
  turned into text" while the recovered transcript was on screen.
