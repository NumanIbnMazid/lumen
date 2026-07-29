# LUM-0152 — The session view discards a diagnosed failure reason and calls it "unexpected"

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1
**Owner:** ux-reviewer (session 5)
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #193
**Related:** LUM-0151, LUM-0132, LUM-0090

## Problem

Reproduced live in the running app, first try, in a clean QA profile
(session `3a294916`: `status=done`, `duration_ms=67,451`,
`recording.encrypted_path` **set**, `transcript_segment` count **0**).

The backend knew the precise cause and logged it twice:

```
[WARN][lumen::ipc::transcription] [recording] live captions blocked: subscription_inactive
[WARN][lumen::ipc::pipeline]      [lumen] meeting follow-up error: Transcription produced no usable lines.
```

What the user is shown instead:

1. **Recap tab** — a yellow banner reading *"An unexpected problem occurred. Try
   again. If it keeps happening, use Copy details below when reporting the issue."*
   The app had a fully diagnosed condition and rendered the generic-unknown-error
   string over it.
2. Directly under that banner it still offers **"Create recap" / "Generate recap"**
   on a session with **zero transcript**. The primary CTA invites an action that
   cannot succeed, and nothing marks the session as empty.
3. **Transcript tab** — bare "No transcript available": no reason, no next action,
   no reassurance that the audio is safe. (The missing next action is LUM-0151.)

The contrast is the proof this is a regression in the hand-off rather than missing
copy. The **in-recording** Pulse banner is genuinely good:

> "Live captions need an active Lumen plan. Claim a free trial or subscribe at
> lumen.app, then open Settings → Cloud & sync and tap Refresh plan."

Specific, and it names the next action. **That honesty is destroyed at stop** — the
known reason is discarded and replaced with "An unexpected problem occurred."

Per the product's own severity rule, a silent or mislabelled failure is the worst
outcome in this product, because the user only discovers it after the meeting is
over and unrepeatable.

## Fix direction

The fix is to **carry the reason that already exists** into the session view, not
to write new copy. `SessionRecapTab.tsx:481-499` already has the machinery — it
maps `payload.reason` through `userMessageForQuotaReason` and falls back to
`describeUnknownError` only when there is no reason. The failure is that the
live-capture reason (`subscription_inactive`, from
`ipc/transcription.rs`'s `live-captions-blocked`) is not persisted with the
session, so by the time the user opens it there is nothing to map.

Two candidate approaches, to be decided by whoever picks this up:

- Persist the terminal live-capture reason on the meeting (or in the stream
  evidence) at stop, and render it in the session view.
- Have the post-processing error carry the originating reason forward instead of
  collapsing to "Transcription produced no usable lines."

Also: suppress or relabel the "Create recap" CTA when the session has zero
transcript segments and no recoverable audio.

## Acceptance criteria

- [x] A session that failed for a known reason shows that reason in the session
      view, in the same specific voice as the in-recording Pulse banner.
      **Running app**, `w3/shots/05-after-recap-plan-blocked.png`. Not merely the
      same voice — the same string: plan reasons route through the identical
      `userMessageForQuotaReason` call the Pulse banner uses, so the two cannot
      drift apart again.
- [x] "An unexpected problem occurred" appears only for genuinely unclassified
      failures. **Running app** for the diagnosed case; the unknown branch is
      photographed separately on `3a294916`
      (`w3/shots/03-after-recap-unknown.png`) and reads *"Lumen did not record
      why this one produced nothing"*, not "unexpected". Unit-covered at
      `captureFailure.test.ts` / `SessionRecapTab.emptystate.test.tsx`.
- [x] A zero-transcript session does not present "Create recap" as its primary
      action. **Running app** — the CTA is gone, the toolbar "Generate recap" is
      disabled with an `aria-describedby` pointing at the visible reason, and the
      panel offers "Transcribe from saved audio" instead.
- [x] Verified in the running app with a window-id screenshot, on a session
      reproduced through the replay harness. Reproduced first try:
      `live captions blocked: subscription_inactive` →
      `meeting follow-up skipped (plan): subscription_inactive` → session
      `a96820d2`, done, 65,793 ms, **0 segments**, audio saved.
- [x] **The reason survives an app restart.** (Added — this is the part the old
      design could not do at all, because the only carrier was a live event.)
      `w3/shots/07-after-restart-recap.png` after a full process restart.

Not verified (stated rather than assumed):

- [ ] Keyboard reachability of the recovery control. Tab never reaches any
      `<button>` on this machine: `defaults read -g AppleKeyboardUIMode` →
      *does not exist* (mode 0, "text boxes and lists only"), and changing a
      system setting is out of scope for the agent. Needs one run with Full
      Keyboard Access enabled. The app does define
      `button:focus-visible { outline: 2px … }` (`index.css:333-338`).
- [ ] Screen-reader announcement. The regions are `<output aria-live="polite">`
      and that is asserted in the DOM, but no VoiceOver run was made.
- [ ] The recovery-*failure* copy on a real failed recovery. Exercising it means
      spending the owner's Speechmatics batch quota against an endpoint that is
      separately broken (422 `config in formData is required`,
      `apps/api/src/providers/batch.ts:106`). Unit-covered only.

## What changed

Root cause was **lost provenance, three times over** — not missing copy:

1. `ipc/transcription.rs:28-47` emits `live-captions-blocked {reason}` as a live
   event; its only consumer is the recording store, torn down at stop.
2. `db/transcript_document.rs:537` returns `Ok(None)` when a meeting has zero
   speakers **and** zero segments, so the document — and its `completion_state` /
   `completion_barrier` / `degradation_signals` — is never written in exactly the
   failing case (fix-mandate item 9). Those fields describe *stream coverage*
   anyway; a plan block is not a degradation signal, so they were never the right
   carrier.
3. `post_meeting.rs` collapsed everything to "Transcription produced no usable
   lines.", which `parse_quota_blocked` cannot classify, so
   `SessionRecapTab` fell through to `describeUnknownError`'s terminal
   `C_UNKNOWN` string.

Fix:

- **NEW** `src-tauri/src/post_meeting/capture_failure.rs` — pure classifier plus a
  bounded JSON sidecar at `<lumen_data_dir>/capture-failures.json` (atomic
  write-then-rename; codes only, no transcript text, paths or account ids).
  A child module of `post_meeting` so no `main.rs` change is needed.
- `ipc/pipeline.rs` classifies + persists on every `summary-error` path and puts
  `code`/`reason` on the event; `post_meeting.rs` clears the record on success.
- `ipc/recovery.rs` — one additive `capture_failure` field on `RecoveryStatus`.
  This is the read path: new Tauri commands must be registered in `main.rs:560`,
  which was outside the implementing agent's ownership.
- **NEW** `src/lib/captureFailure.ts`, `src/hooks/useMeetingRecoveryStatus.ts`;
  `SessionRecapTab.tsx` renders the honest empty state and disables the recap
  action; `SessionRecoveryAction.tsx` states the reason inline instead of the
  dead-end *"See the Recap tab for details"*.

Accessibility measured numerically: **`--lumen-text-muted` fails 4.5:1 in all
four themes (3.00–3.82:1)** and was in use for the explanatory copy on both
surfaces; both now use `--lumen-text-secondary` (4.96–9.63:1).

## Out of scope, filed as follow-ups

- **Meetings list still gives no sign a session is empty.** No backend work
  needed — `SessionRow.segmentCount` is already populated. Exact proposed diff
  for `pages/SessionsList.tsx:717-729` is in
  `docs/project/handoffs/session5/W3-empty-state.md`.
- **Transcript tab does not name the reason** (only the Recap tab does).
  `LiveTranscript.tsx` was owned by another agent this round.
- **Repo-wide `--lumen-text-muted` contrast sweep** (`themes.css:135, 319, 474,
  648`), 14+ usages in `index.css` alone.
- **Cleaner provenance:** have `emit_live_captions_kickoff_failure`
  (`ipc/transcription.rs:28-47`) call `capture_failure::record()` directly at the
  instant it emits, making the record a direct observation rather than a
  same-moment re-read of `cloud::quota::live_block_reason`.

## Notes

Related but distinct from LUM-0132 (empty recap accepted as a normal result).
This ticket is about a *known* reason being thrown away; LUM-0132 is about an
empty result being treated as success.

Nothing was committed, so this stays **In Progress**: per LUM-0147 an "In Review"
with no `Landed:` reference is unfalsifiable, which is the exact process defect
that let a "done" ticket hit the owner in a real meeting.

- 2026-07-29 (session 6) — **Two live regressions of this ticket's own subject, found by the
  live QA run (`handoffs/session6/W11-live-e2e.md`). Appended rather than duplicated.**

  **(a) A vendor *connection* failure is misclassified as `no_speech_detected`.** The app log
  carries the true cause — `session token request failed` — but the session view told the user
  Lumen *"processed the audio and found nothing"* and advised checking the microphone. **Both
  statements are false**, and the Pulse window had been showing *"Listening… Sound is coming
  through. Captions are still on the way."* for the whole recording, so the product contradicted
  itself across two of its own surfaces. This is the exact failure this ticket exists to prevent:
  a known reason replaced by a plausible wrong one. It is **not** missing copy — the correct
  wording already exists and appeared later on the same screen — so the defect is in the
  classifier, which is the cheaper half to fix. Severity is higher than a generic wrong string,
  because "check your microphone" sends the user to debug hardware that was working.

  **(b) The capture-failure banner is not cleared after a successful recovery.** After
  "Transcribe from saved audio" completed and the recovered transcript was **visible on screen**,
  the banner still claimed the session *"never turned into text"*. The durable sidecar this
  ticket introduced (`post_meeting/capture_failure.rs`) is written on failure but nothing
  invalidates it on success, so a resolved failure is preserved as a permanent accusation. The
  invalidation point is the same one that already works for the meetings-list pill:
  `segmentCount` / `COUNT(transcript_segment.id)` becoming non-zero.

  Both are honesty failures rather than aesthetic ones, which is the priority order for this
  surface. Neither is fixed; nothing is committed.
