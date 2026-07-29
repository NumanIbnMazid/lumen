# W40 — Pulse honest state: fix coverage + visual proof (LUM-0174, session 9, 2026-07-29)

Continues `session8/W34-pulse-capture-truth.md`. W34 established the defect by measurement
and captured three "before" screenshots. The fix was written but the **visual proof was never
captured** — the agent was killed while relaunching the app. W40 audits the fix against all
seven established points and photographs the result.

Standing constraints honoured: read-only git only (`diff`/`show`/`log`/`status`); no file
under `src-tauri/src/` or `docs/project/tickets/` touched; `~/.lumen` never written
(baseline + after-check in §5); every AX action and screenshot PID/window-id targeted.

---

## 1. Coverage audit — all seven points, read from the working tree

Verdict up front: **7 of 7 are covered in code.** The fix is real, not partial. Two of the
five W34 root causes are fixed *transitively* (the derivation was left alone because the
value it derives from no longer gets destroyed) — worth naming, because a reader checking
only for changed lines at those two file:line refs would wrongly conclude they were missed.

| # | W34 ref | Defect | Status | Mechanism now |
|---|---|---|---|---|
| RC1 | `useRecording.ts:746` | `dismissLiveCaptionsWarning()` nulled `liveCaptionsWarning` — deleting the only in-session record of the refusal | **Fixed** | New separate `liveCaptionsWarningDismissed: boolean`. `dismissLiveCaptionsWarning` (now `:843-847`) sets that flag; the reason string is never cleared by the user. |
| RC2 | `Pulse.tsx:133-140` | `transcriptPlanNotice` derived from the nullable string, so the deletion propagated | **Fixed transitively** | Derivation unchanged at `Pulse.tsx:134-141` — deliberately. It reads `liveCaptionsWarning`, *not* the dismissed flag, so the notice survives the gesture and keeps feeding the caption surface. |
| RC3 | `PulseTranscriptPanel.tsx:205` | With `planNotice` gone, panel fell through to `PulseListeningPlaceholder`, which asserts captions are coming | **Fixed transitively** | Guard still `if (planNotice && !hasTranscript)` (`:221`), but `planNotice` no longer disappears. Mid-session block *after* captions landed is covered separately by the compact banner at `:236`. |
| RC4 | `PulseTranscriptPanel.tsx:55-63` | Header green dot + `Live` pill unconditional — lied even before any dismissal | **Fixed** | `PulseTranscriptHeader` takes `blocked` (`:323` passes `Boolean(planNotice)`); dot switches to `--lumen-status-warn-text` and the pill renders `Off` (`lumen-pill-warn`) instead of `Live`. |
| RC5 | `Pulse.tsx:556` | Collapsed capture strip suppressed by `!transcriptPlanNotice`, so after dismissal it returned saying *"Listening… Captions appear after a few seconds of speech."* | **Fixed** | Both gates removed. `PulseCaptureProgress` now renders in **both** disclosure states and receives `blockedMessage={transcriptPlanNotice}`. |
| D2 | `useRecording.ts:271-274` | `status === 'waiting' ? message : null` — every terminal kickoff message received and thrown away | **Fixed** | `setLiveCaptionsKickoffState` (`:315-334`): only `started` clears the notice; every other status with a non-empty message *sets* it, routed through `backendMessageForUser` so a raw `quota_blocked:{…}` envelope can never reach the screen. |
| D3 | `Pulse.tsx:597` | Whole non-quota failure class rendered only inside `showRecordingChrome`, which defaults `false` — shown to nobody | **Fixed (two layers)** | Frontend: the `error` banner moved *out* of the `showRecordingChrome` block to `Pulse.tsx:742-766`, always visible during a recording. Backend (concurrent Rust workstream, not mine): `emit_live_captions_kickoff_failure` now *also* emits `live-captions-blocked` for the non-quota class (`ipc/transcription.rs:120-141`), so it reaches the strip and the header pill too, not just a text banner. |

### Dependencies verified to actually exist (a fix referencing a missing symbol fails silently)

| Referenced by the fix | Exists? |
|---|---|
| `invoke('get_live_captions_block')` | Yes — `ipc/transcription.rs:93`, registered `main.rs:647`. |
| Its payload shape `{meetingId, reason, message}` | Yes — `LiveCaptionBlock` is `#[serde(rename_all = "camelCase")]` (`transcription.rs:46-56`), matches the TS type exactly. |
| `lumen-pill-warn` class | Yes — `index.css:911`. |
| `--lumen-status-warn-text` token | Yes — all four themes (`themes.css:176, 373, 535, 706`). |
| `liveCaptionsWarningDismissed` reaching `Pulse.tsx` | Yes — `UseRecordingReturn extends RecordingState` and both hooks spread `...state` (`:858`, `:881`). Not a phantom field. |
| `captureProgressState` `'blocked'` kind | Yes — `lib/captureProgress.ts`, highest precedence, above `captioning`. |

### One genuine gap closed while auditing (the non-quota message would have been mislabelled)

`quotaWarningMessage(reason, fallback)` is what `setLiveCaptionsBlocked` runs every incoming
refusal through. For the D3 class Rust sends `reason: null` + an already-user-ready sentence.
Without a passthrough branch, that falls to `userMessageForQuotaReason(null)` — i.e. **plan
copy for a network fault**, blaming the user's billing for a dead API. The fix adds the
passthrough (`useRecording.ts:263-268`). Confirmed present.

## 2. Beyond the seven — what the fix adds that W34 did not ask for

- `reconcileLiveCaptionsBlock()` (`useRecording.ts:362-388`) pulls the refusal from Rust on
  attach. This closes a hole W34 never tested: Tauri does not replay events to a listener
  that registers later, so a Pulse webview that reloaded — or the cold-start fallback path
  that builds it *after* `start_recording` already failed the kick-off — would never have
  seen `live-captions-blocked` at all and would have sat on "Captions appear after a few
  seconds of speech" for the entire meeting. The event stays the fast path; this is the one
  that cannot be missed.
- The refusal escalates the strip's live region to `aria-live="assertive"`
  (`PulseCaptureProgress.tsx:73`) and stops the marching dots — the dots are the universal
  "still working on it" cue and would contradict the words. This directly answers W34 §5:
  the app's only live region used to be switched **off** in exactly the two situations that
  mattered (expanded panel, plan refusal).

## 3. Evidence — the refusal really fired in THIS run

A green screenshot on a run where the refusal never happened proves nothing, so this is the
control. From my instance's own stdout log (`<scratch>/w40/app.log`, lines 17 and 22) — not
the shared `~/Library/Logs/app.lumen.desktop/lumen.log`, which the owner's concurrent
instance also writes to:

```
[2026-07-29][18:12:08][WARN][lumen::ipc::transcription] [recording] live captions blocked: subscription_inactive
[2026-07-29][18:12:08][WARN][lumen::ipc::transcription] [recording] live captions blocked: subscription_inactive
```

Twice, exactly as W34 §1 — `start_recording`'s kickoff plus the frontend's
`start_transcription` fallback. The backend also wrote its durable record to the QA root, so
the post-meeting surface still has the truth it had before:

```json
{"<meeting-id>":{"code":"plan_blocked","reason":"subscription_inactive","atMs":1785327246468}}
```

**Run identity.** My PID `35711`, main window id `6658`, Pulse window id `6659`. The owner's
own `tauri dev` (supervisor PID `30101`) relaunched his app three times during my window
(PIDs `22123` → `38151` → `44758`), and **his main window sat at exactly the same screen
coordinates as mine** (`x=-2560 y=30 w=2560 h=1359`). Every screenshot below is
`screencapture -l<window-id>` and every interaction is an `AXPress` resolved through
`AXUIElementCreateApplication(35711)`. No screen-coordinate click was issued at any point;
a region capture here would have silently photographed the wrong app.

## 4. Screenshots — the honest state

Saved next to the W34 set, under
`<private-scratchpad>/w40/shots/`.

| moment | W34 "before" | W40 "after" | what changed |
|---|---|---|---|
| collapsed, immediately after refusal | `w34/shots/01-pulse-collapsed.png` | **`w40/shots/01-collapsed-after-refusal.png`** | Was: honest banner only. Now: an always-on capture strip above it — amber dot, **`Captions off`**, and the reason — plus the same banner. |
| Captions panel expanded | `w34/shots/02-pulse-captions.png` | **`w40/shots/02-captions-expanded.png`** | Was: honest banner **but a green dot and a `Live` badge** in the panel header. Now: **amber dot + `Off` pill**. RC4 photographed. |
| after pressing the banner's `✕` | `w34/shots/03-after-dismiss.png` | **`w40/shots/03-after-dismiss.png`** | Was: **the outright lie** — green dot, `Live` badge, *"Listening…"*, *"Captions appear after a few seconds of speech."* Now: banner hidden (that is all `✕` should do), while the strip still reads **`Captions off`**, the header still reads **`Off`**, and the panel still explains *"Live captions paused … Audio is still recording."* |
| collapsed, after dismissal | — (W34 §3 pt 5 predicted it) | **`w40/shots/04-collapsed-after-dismiss.png`** | The precise surface RC5 said would "come *back* saying Listening…". It now reads **`Captions off — Live captions need an active Lumen plan…`**. |

### Accessibility, measured the same way as W34 §5

`axprobe live 35711` counts elements exposing `AXARIALive != off`.

| moment | W34 live regions | W40 live regions |
|---|---|---|
| recording, refusal banner on screen | **0** | **1** — `aria-live=assertive`, `AXApplicationStatus`, title *"Captions off. Live captions need an active Lumen plan…"* |
| recording, after dismissing the banner | **0** | **2** (the strip, plus the panel's *"Live captions paused"* region) |

The refusal is now announced rather than merely drawn. The `assertive` level is deliberate:
a capture failure discovered after the meeting cannot be undone.

## 5. Owner-data isolation

| check | baseline 18:05:08 | after the run |
|---|---|---|
| `~/.lumen/lumen.db` mtime / size | `1785314008` / `66985984` | `1785327244` / **`66985984` (size identical)** |
| `find ~/.lumen -newermt '2026-07-29 18:05:08' -type f` | — | **NOT empty**: `config.json`, `lumen.db`, `lumen.db-wal`, `lumen.db-shm` |

**The find is not empty, and I am not going to pretend otherwise.** It was not me. Attribution,
by read-only `lsof` sampled twice across the run:

| pid | started | `~/.lumen` handles | `w40/qa-root` handles |
|---|---|---|---|
| **35711 (mine)** | 18:11:06 | **0** | **5** |
| 22123 / 38151 / 44758 (owner's `tauri dev`, supervisor 30101) | 18:06:40 / ~18:12 / 18:14:34 | 5 | 0 |

The owner's `tauri dev` relaunched his app three times inside my window; each cold start
rewrites `config.json` and opens the database, which is exactly the four paths listed. SQLite
holds its database open for the process lifetime, so an instance that had ever opened
`~/.lumen/lumen.db` would still be holding it — mine never did, at any sample.

Decisive check — the meeting my run created exists in the QA root and **nowhere else**:

| query (read-only, `mode=ro`) | result |
|---|---|
| `select count(*) from meeting where id='83867a67-…'` on `~/.lumen/lumen.db` | **0** |
| `select count(*) from meeting` on `~/.lumen/lumen.db` | 334 (owner's, untouched) |
| `select group_concat(id) from meeting` on `w40/qa-root/lumen.db` | `83867a67-…` (only mine) |

QA root used: `<scratch>/w40/qa-root`, seeded with **only** `config.json` copied from the W34
root (so the first-run wizard is skipped) and no database — which is what makes
`verified_cached_entitlement()` `None` and reproduces `subscription_inactive` honestly. The
W34 root and its screenshots were left untouched as evidence.

## 6. Verification status — what is proven and what is not

**Green (reproduced live and photographed):** RC1, RC2, RC3, RC4, RC5. The dismissal
gesture no longer destroys the fact; the header no longer shows green/`Live` over a refused
stream; the collapsed strip no longer reverts to a promise.

**Green (code + live, but the live proof is indirect):** D2. Only `started` clears the notice
now. The run exercised the `live-captions-blocked` path, not a terminal
`live-captions-kickoff-state`, so the four terminal messages
(`another_session_active`, `recording_no_longer_active`, `previous_session_never_released`,
`kickoff_error`) were **not** individually triggered on screen. The logic is a
three-line reducer verified by reading and by unit tests, but it is not photographed.

**Amber (not reproduced live — stated plainly):** D3's non-quota class. Triggering it needs a
*valid* cached entitlement plus a dead API, so the code passes the plan gate and then fails at
`mint_session_token`. The QA root deliberately has no entitlement cache, and
`verified_cached_entitlement()` will not accept a hand-forged one, so this run could not reach
that branch. What I can state: the frontend `error` banner is now a sibling of the plan notice
*outside* the `showRecordingChrome` block, and the plan notice **is observably rendering in
this run while `Details` is collapsed** (`showRecordingChrome === false`) — so the enclosing
scope is proven visible; and Rust now additionally routes that class through
`live-captions-blocked` (`transcription.rs:120-141`), which is the carrier this run *did*
photograph end to end. Session 6 (`W11-live-e2e.md` §5.1) is the run that observed D3 live in
the old build; a re-run of that exact scenario is the outstanding item.

**Residual nit (not fixed, deliberately):** the `✕` still carries
`aria-label="Dismiss plan notice"` (`Pulse.tsx:76`). It is now accurate — it dismisses the
notice and nothing else — but "Hide plan details" would describe the new behaviour better,
since the status itself is no longer dismissible. Left alone to avoid churning a label at the
end of a verification pass.

## 7. Repro recipe (unchanged from W34 §0, re-validated)

`<scratch>/w40/run-app.sh` + `<scratch>/w40/axdrive2` (PID-targeted AX driver: `dump` /
`find` / `press`; no screen coordinates). `<scratch>/w34/winpid` lists window ids per PID and
`<scratch>/w34/axprobe live <pid>` counts live regions. Frontend is served from the vite dev
server on `localhost:1420`, so the running app is the working tree, not the stale `dist/`
(which is from 2026-07-28 and predates this fix — a `dist`-based run would have proved
nothing).
