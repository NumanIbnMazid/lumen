# LUM-0174 — Pulse shows a green dot, a `Live` badge and "Captions appear after a few seconds" after the backend refused to caption at all

**Status:** Ready
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-09-26
**Issue:** #235
**Landed:**
**Related:** LUM-0175 (same honesty class on the live-transcript empty state), LUM-0164,
LUM-0134, `docs/project/handoffs/session8/W34-pulse-capture-truth.md` (reproduction),
`docs/project/handoffs/session9/W40-pulse-honest-state.md` (fix audit)

## Problem

During a live meeting the Pulse HUD displayed a green status dot, a `Live` badge, and
*"Listening… Captions appear after a few seconds of speech."* while the backend had already
refused to produce any live captions at all. The product asserted it was working while it was
not, and the user could only discover this after the meeting had ended and become unrepeatable.

Reproduced natively (`W34` §0–§2) against a scratch data root, with `subscription_inactive`
produced by the **real code path** rather than a stub — a root with no entitlement cache makes
`cloud/quota.rs:67 live_block_reason()` return `Some("subscription_inactive")`. The backend logged
the refusal twice:

```
[recording] live captions blocked: subscription_inactive
```

The UI's behaviour across three observed states:

| state | what Pulse showed |
|---|---|
| collapsed, immediately after refusal | **Honest** — the plan-notice sentence |
| Captions panel expanded | Honest banner, **but the header still showed a green dot and a `Live` badge** |
| after pressing the banner's `✕` | **The reported failure exactly** — green dot + `Live` badge + *"Listening…"* + *"Captions appear after a few seconds of speech."* |

So the refusal *is* emitted, *is* received by the Pulse webview, and *is* rendered — and is then
destroyed by a user gesture presented as "hide this banner". The green dot and `Live` badge half
reproduces **unconditionally**, before any dismissal, because those two never consult the refusal.

### Root causes (file:line, from W34 §3–§4)

1. `apps/desktop/src/hooks/useRecording.ts:746` — `dismissLiveCaptionsWarning()` nulls
   `liveCaptionsWarning`. That string is the **only** in-session record that captures were
   refused; nulling it does not hide a banner, it deletes the fact.
2. `apps/desktop/src/windows/Pulse.tsx:133-140` — `transcriptPlanNotice` derives from that same
   nullable string, so the deletion propagates to the caption surface.
3. `apps/desktop/src/windows/PulseTranscriptPanel.tsx:205` — the honest placeholder is chosen by
   `if (planNotice && !hasTranscript)`; with `planNotice` gone the panel falls through to a
   placeholder that **asserts** captions are on the way.
4. `apps/desktop/src/windows/PulseTranscriptPanel.tsx:55-63` — the header's green dot and `Live`
   pill are unconditional and never consult `planNotice`.
5. `apps/desktop/src/windows/Pulse.tsx:556` — the collapsed capture strip is suppressed by
   `!transcriptPlanNotice`, so after a dismissal it returns saying *"Listening… Captions appear
   after a few seconds of speech."*

Two further defects of the same class were found on the way, one worse than the original:

- **D2 — every terminal kickoff message is received and deliberately discarded.**
  `useRecording.ts:271-274` nulls the warning for any kickoff status that is not `waiting`. Rust
  emits four terminal messages with user-ready sentences (`ipc/transcription.rs:368, 490, 511,
  555`), including *"Live captions did not start: another recording is still active."* The
  frontend receives each and deletes it. **Needs no user gesture.**
- **D3 — the whole non-quota failure class is invisible in default Pulse.**
  `emit_live_captions_kickoff_failure` routes every non-`quota_blocked` failure to the store's
  `error` field, which Pulse renders only inside the `showRecordingChrome` block
  (`Pulse.tsx:597`) — and that defaults to `false`. Session 6 measured this live: with the API
  dead, the app logged a kick-off failure while Pulse said *"Listening… Sound is coming through.
  Captions are still on the way."* (`session6/W11-live-e2e.md` §5.1). **Broader than the original
  and also needs no gesture.**

The backend holds the truth durably — after stop, the QA root contained a persisted
`{"code":"plan_blocked","reason":"subscription_inactive"}` record, which is why the post-meeting
surface was honest. **The live surface is the only layer that forgets.**

### Accessibility, measured under this exact failure (W34 §5)

`AXARIALive != off` element counts on the running app: **0 before Record, 0 with the refusal
banner on screen, 0 after dismissing it.** `PulseCaptureProgress.tsx:59` does carry
`aria-live="polite"`, but it renders only when `!showTranscript && !transcriptPlanNotice` — it is
switched off in precisely the two situations that matter, an expanded panel and a plan refusal.

## Goals

- While a recording is running, every capture surface reflects whether captions are actually being
  produced.
- A refusal cannot be erased by a gesture whose advertised meaning is "hide this banner".
- The failure is announced to assistive technology, not only drawn.

## Non-goals

- Changing entitlement or quota policy, or what counts as a blocked plan.
- The live-transcript empty-state copy in the main window — LUM-0175.
- Retroactively repairing meetings already recorded without captions.

## User stories

- As someone recording a meeting I cannot repeat, I want the app to tell me immediately that it is
  not captioning, so that I can fix it while the meeting is still happening.
- As a VoiceOver user, I want a capture failure announced, not signalled by a colour I cannot see.

## Scope

### In scope

- `apps/desktop/src/hooks/useRecording.ts` — refusal lifetime, kickoff-status handling, and
  reconciliation on attach.
- `apps/desktop/src/windows/Pulse.tsx` and `PulseTranscriptPanel.tsx` — header dot/pill, the
  placeholder choice, the collapsed strip's render gates, and the `error` banner's gate.
- `apps/desktop/src/components/PulseCaptureProgress.tsx` — live-region behaviour under a block.

### Out of scope

- Entitlement/quota logic in `cloud/quota.rs`.
- The post-meeting surfaces, which were measured honest.

## Implementation plan

- Separate "the refusal happened" from "the user dismissed the banner": a distinct
  `liveCaptionsWarningDismissed` flag, so the reason string is never cleared by a user gesture.
- Make the header's dot and pill take the blocked state and render a warn colour and an `Off`
  pill rather than green + `Live`.
- Remove the render gates that suppress the capture strip when a plan notice exists, and pass the
  blocked message into it, so the strip is present in both disclosure states.
- Only a `started` kickoff status may clear the notice; every other status with a non-empty message
  must **set** it, routed through a user-message mapper so a raw backend envelope can never reach
  the screen.
- Move the `error` banner out of the `showRecordingChrome` block so the non-quota class (D3) is
  visible during a recording.
- Reconcile on attach by pulling the current block from Rust, because Tauri does not replay events
  to a listener that registers later — a reloaded or late-built Pulse webview would otherwise never
  see the refusal at all.
- Escalate the strip's live region to `assertive` under a block and stop the marching dots, which
  are the universal "still working" cue and would contradict the words.

## Data model / migrations

None. The durable `plan_blocked` record already exists.

## Acceptance criteria

- [ ] With captions refused, no Pulse surface shows a green dot, a `Live` badge, or any sentence
      asserting captions are coming — in **either** disclosure state.
- [ ] Dismissing the banner does not restore any success-implying UI.
- [ ] A terminal kickoff message with a non-`waiting` status is displayed, not discarded (D2).
- [ ] A non-quota kick-off failure is visible in default Pulse without expanding chrome (D3).
- [ ] A Pulse webview that attaches **after** the refusal still shows it.
- [ ] Under a block, at least one live region is present and announces the state; the AX count is
      no longer 0.
- [ ] A raw backend envelope (e.g. `quota_blocked:{…}`) can never reach the screen.
- [ ] A network/auth fault is not described to the user as a billing problem.

## Verification

- [ ] Reproduce with the W34 harness — scratch root, no entitlement cache, file-as-mic — and
      re-photograph all three states. **Never against `~/.lumen`.**
- [ ] Re-run the AX live-region count at the same three moments.
- [ ] Exercise the D2 and D3 paths explicitly; neither is reachable via the plan-refusal path.
- [ ] `tsc --noEmit` and `biome check` clean on touched files; unit tests read from the summary
      line, not the exit code.

## Risks / edge cases

- **A block that arrives after captions have already landed** is a different state from a block at
  kick-off; the panel must not discard existing transcript text to show a banner.
- **Realm separation.** Pulse is a separate webview with its own copy of this state; a fix applied
  in both realms can double-announce for a user with both windows open.
- **Over-correcting into false alarm.** Silence is not failure — the honest signal is the backend's
  refusal record, not the absence of text (the same trap LUM-0164 documented for stall detection).
- `assertive` is deliberately reserved for the block; using it for ordinary progress would make the
  app talk over the meeting.

## Notes / updates

- 2026-07-29 (W34) — Reproduced natively; five root causes plus D2 and D3 identified at file:line;
  three "before" screenshots captured; AX live-region count measured 0/0/0. The originating
  hypothesis ("the UI never receives the refusal") was **refuted** — it receives it and then
  destroys it on a gesture.
- 2026-07-29 (W40) — Fix audited against all seven points: **7 of 7 covered in the working tree.**
  Two of the five root causes are fixed *transitively* (the derivation was left alone because the
  value it derives from is no longer destroyed), so a reader diffing only those two file:line refs
  would wrongly conclude they were missed. W40 also closed a gap found while auditing: a non-quota
  message with `reason: null` would have fallen through to plan copy, blaming the user's billing
  for a dead API.
- 2026-07-29 (W41) — Ticket filed. The id was already load-bearing before the file existed:
  LUM-0175's `**Related:**` line cites it and production comments reference it, so it was a
  dangling reference. **Visual proof was still being captured when this was written** — W40 §3–§5
  (evidence, screenshots, owner-data isolation) were unfilled. Check that file before treating the
  fix as verified. **Nothing committed; status stays In Progress** — `main` is `1b01946` and
  nothing in this arc has merged.

## Board sync — 2026-09-26

Ready: Nobody is working on this now, so it moves out of In Progress. The ticket's own note says the fix was audited as "7 of 7 covered in the working tree" but explicitly never committed — this needs someone to commit/merge already-done work, not redo the investigation
