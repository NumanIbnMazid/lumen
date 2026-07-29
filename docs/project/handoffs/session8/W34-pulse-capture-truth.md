# W34 — Pulse tells the truth about a refused capture (LUM-0174, session 8, 2026-07-29)

Brief: a live QA pass saw the Pulse surface show a green dot + a `Live` badge +
*"Listening… Captions appear after a few seconds of speech"* while the backend had refused
live captions with `subscription_inactive`. Establish **by measurement** whether the UI
never receives the refusal, receives it and drops it, or receives it and renders success.

Standing constraints honoured: no git state-changing command; `~/.lumen` never written
(baseline + after check in §5).

---

## 0. Harness — a native reproduction that costs nothing and touches nothing

`docs/project/handoffs/session6/W11-live-e2e.md` established the isolated app runner. W34
reuses it with one new idea that makes `subscription_inactive` reproducible with **no
account, no network, no vendor spend**:

| var | value | why |
|---|---|---|
| `LUMEN_TEST_REPLAY=1` + `LUMEN_TEST_DATA_DIR` | fresh scratch root | `runtime_paths.rs:93` redirects off `~/.lumen` |
| `LUMEN_TEST_API_TOKEN` / `LUMEN_TEST_API_USER_ID` | dummies | `supabase_auth.rs:347 seed_debug_api_session_from_env` seeds a debug session, so `require_managed_cloud_session()` returns `Ok` |
| `LUMEN_TEST_API_URL` | `127.0.0.1:8899`, **deliberately dead** | makes `cloud_platform_configured()` true → `is_managed_mode()` true. The API is never contacted on this path |
| `LUMEN_TEST_AUDIO_FILE` | 12 s WAV | file-as-mic (`audio/mod.rs:200`), no microphone needed |

The scratch root has **no entitlement cache**, so
`cloud/quota.rs:71 verified_cached_entitlement()` is `None` and
`cloud/quota.rs:67 live_block_reason()` returns `Some("subscription_inactive")` — the exact
observed condition, produced by the real code path rather than a stub.

Runner: `<scratch>/w34/run-app.sh`. My instance PID `69298`, main window `5556`, Pulse
window `5557`. The owner's own `tauri dev` instance was running concurrently on a different
PID; every AX action and every screenshot in this run is **PID/window-id targeted**, never a
screen-coordinate click, so nothing could leak into his instance.

## 1. Reproduced — the log line the brief describes

```
[14:15:13][WARN][lumen::ipc::transcription] [recording] live captions blocked: subscription_inactive
[14:15:13][WARN][lumen::ipc::transcription] [recording] live captions blocked: subscription_inactive
```

(twice: `start_recording`'s kickoff plus the frontend's `start_transcription` fallback.)

## 2. What the UI actually did — the brief's hypothesis is PARTLY WRONG

| state | shot | what Pulse showed |
|---|---|---|
| collapsed, immediately after refusal | `01-pulse-collapsed.png` | **Honest.** *"Live captions need an active Lumen plan. Claim a free trial or subscribe at lumen.app, then open Settings → Cloud & sync and tap Refresh plan."* |
| Captions panel expanded | `02-pulse-captions.png` | **Honest banner** — *"Live captions paused"* + the same sentence + *"Audio is still recording."* — **but the panel header still shows a green dot and a `Live` badge.** |
| after pressing the banner's `✕` | `03-after-dismiss.png` | **The reported lie, exactly.** Green dot + `Live` badge + *"Listening…"* + *"Captions appear after a few seconds of speech."* |

So on this build the refusal **is** emitted, **is** received by the Pulse webview, and **is**
rendered honestly — until the user presses the dismiss control. None of the three candidate
mechanisms in the brief is right as stated. The correct one is a fourth:

> **The refusal is received and rendered, and then destroyed by a user gesture that is
> presented as "hide this banner".**

The green-dot + `Live`-badge half of the observation reproduces *unconditionally* — those two
are hard-coded and never consult the refusal at all.

## 3. Root cause (file:line)

1. `apps/desktop/src/hooks/useRecording.ts:746` — `dismissLiveCaptionsWarning()` does
   `setState(s => ({ ...s, liveCaptionsWarning: null }))`. That string is the **only**
   in-session record that captures were refused. Nulling it does not hide a banner; it
   deletes the fact.
2. `apps/desktop/src/windows/Pulse.tsx:133-140` — `transcriptPlanNotice` is derived from
   that same nullable string, so the deletion propagates to the caption surface.
3. `apps/desktop/src/windows/PulseTranscriptPanel.tsx:205` — the honest placeholder is
   chosen by `if (planNotice && !hasTranscript)`. With `planNotice` gone, the panel falls
   through to `PulseCaptionsGate` → `PulseListeningPlaceholder` (line 128), which **asserts**
   captions are on the way.
4. `apps/desktop/src/windows/PulseTranscriptPanel.tsx:55-63` — the header's green dot
   (`--lumen-status-success-text`) and `Live` pill are unconditional. They never consult
   `planNotice`, so they lie even in state 2 above, before any dismissal.
5. `apps/desktop/src/windows/Pulse.tsx:556` — the collapsed capture strip is suppressed by
   `!transcriptPlanNotice`, so after a dismissal it comes *back* saying *"Listening…
   Captions appear after a few seconds of speech."*

The backend, by contrast, holds the truth durably: after stop, the QA root contained

```json
{"<meeting-id>": {"code":"plan_blocked","reason":"subscription_inactive","atMs":…}}
```

which is why the post-meeting surface was honest. The live surface is the only layer that
forgets.

## 4. Second and third defects found on the way (same class, one worse)

**D2 — every terminal kickoff message is received and deliberately thrown away.**
`useRecording.ts:271-274`:

```ts
liveCaptionsWarning: payload.status === 'waiting' ? (payload.message ?? null) : null,
```

Any `live-captions-kickoff-state` whose status is not `waiting` **nulls** the warning. Rust
emits four such terminal messages with honest, user-ready sentences
(`ipc/transcription.rs:368, 490, 511, 555`) — including
*"Live captions did not start: another recording is still active."*, which
`PendingDecision::Refuse` emits unconditionally. The frontend receives each of them and
deletes it. This is the pure "receives it and drops it" case, and unlike D1 it needs no user
gesture.

**D3 — the whole non-quota failure class is invisible in default Pulse.**
`emit_live_captions_kickoff_failure` (`ipc/transcription.rs:43-46`) routes every
non-`quota_blocked` failure to `transcription-error` → the store's `error` field. Pulse
renders `error` only inside the `showRecordingChrome` block (`Pulse.tsx:597`), and
`showRecordingChrome` defaults to `false`. So *"Sign in under Settings → Cloud & sync…"*,
*"session token request failed"*, and the give-up-after-timeout message are all shown to
nobody. This is not new: session 6 measured it live — with the API dead, the app logged
`[recording] Speechmatics kick-off failed: session token request failed` while Pulse said
*"Listening… Sound is coming through. Captions are still on the way."*
(`session6/W11-live-e2e.md` §5.1). D3 is **worse than D1**: broader, and it needs no gesture.

## 5. Accessibility measurement (scope added mid-task by the orchestrator)

`axprobe live <pid>` walks the same AX tree VoiceOver consumes and counts elements exposing
`AXARIALive != off`.

| moment | AX elements | live regions |
|---|---|---|
| before Record | 237 | **0** |
| recording, refusal banner on screen | 250 | **0** |
| recording, after dismissing the banner | 272 | **0** |

The orchestrator's "zero live regions" observation is **confirmed under this exact failure**,
and the mechanism is now known rather than assumed: `PulseCaptureProgress`
(`components/PulseCaptureProgress.tsx:59`) *does* carry `aria-live="polite"`, but it is
rendered only when `!showTranscript && !transcriptPlanNotice` (`Pulse.tsx:556`) — i.e. it is
switched off in precisely the two situations that matter, an expanded panel and a plan
refusal. `PulsePlanNotice` and the expanded placeholder carry no live region at all.

## 6. Owner-data isolation

| check | baseline 14:11 | after the run |
|---|---|---|
| `~/.lumen/lumen.db` mtime / size | `2026-07-29 14:11:41` / `66985984` | see §9 |

(Continued below as the fix and re-verification proceed.)
