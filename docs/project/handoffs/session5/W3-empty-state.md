
## W3 — LUM-0152 RESULT (ux-reviewer, session 5, 2026-07-29)

**Fixed and verified at evidence tier 3 (the running Tauri app, driven as a user,
window-id screenshots), with the failure reproduced end to end in a clean run.**
Details below; the trace that preceded this is in the earlier W3 block.

Screenshots live under
`/private/tmp/claude-501/-Users-numanibnmazid-Workspace-Personal-Projects-lumen/e1d1c174-a960-4655-96bb-0ba2de057c7e/scratchpad/`
— session-4 "before" shots in `shots/`, session-5 "after" shots in `w3/shots/`.
All are `screencapture -l <CGWindowID>` window captures, never region captures.

### What the running app now does — before/after on the SAME session

| | before (session 4, `shots/03-empty-session.png`) | after (session 5, `w3/shots/03-after-recap-unknown.png`) |
|---|---|---|
| session | `3a294916` / `Session-260728-2116-ZGVZ`, done, 1:07, audio 6.2 MB, **0 segments** | identical row, same QA DB |
| banner | *"An unexpected problem occurred. Try again…"* | gone |
| headline | "Turn this recording into a useful recap" | **"This session has no transcript"** |
| explanation | none | *"Lumen did not record why this one produced nothing. Your audio and notes are unchanged."* + *"A recap is written from the transcript, so there is nothing to summarise until this session has one."* |
| primary CTA | **"Create recap"** (cannot succeed) | **absent**; instead *"The audio for this session was saved (6.2 MB) and can still be transcribed."* + **Transcribe from saved audio** |
| toolbar "Generate recap" | enabled | **disabled** (verified visually, `w3/shots/t1.png`) |

That session predates the fix, so it correctly lands in the **honest-unknown**
branch. The specific branch was proved by a fresh end-to-end run:

**Live repro, first try, same harness** (`w3/app.log`):
```
[04:47:49][WARN][lumen::ipc::recording]     [cloud] managed config refresh before recording failed: config signature invalid
[04:47:50][WARN][lumen::ipc::transcription] [recording] live captions blocked: subscription_inactive
[04:48:55][WARN][lumen::ipc::pipeline]      [lumen] meeting follow-up skipped (plan): subscription_inactive   ← NEW classification
```
Session `a96820d2` / `Session-260728-2247-JS6D`, `done`, 65,793 ms, **0 segments**,
audio saved. Persisted record (`qa-root/capture-failures.json`):
```json
{ "a96820d2-…": { "code": "plan_blocked", "reason": "subscription_inactive", "atMs": 1785278935992 } }
```

- **During recording** (`w3/shots/04-pulse.png`, Pulse window id): *"Live captions
  need an active Lumen plan. Claim a free trial or subscribe at lumen.app, then
  open Settings → Cloud & sync and tap Refresh plan."*
- **After stop** (`w3/shots/05-after-recap-plan-blocked.png`): the session view
  shows **that same sentence**, both in the banner and under the headline
  *"Live captions were blocked for this session"*. Not paraphrased — the copy is
  produced by the same `userMessageForQuotaReason` call the Pulse banner uses, so
  the two cannot drift.
- **After a full app restart** (`w3/shots/07-after-restart-recap.png`): the
  explanation is **still there**. This is the load-bearing claim — the live
  `summary-error` banner is correctly gone, and the durable panel still names the
  reason. Restart-durability is what the previous design lacked entirely.

### The change

Rust (mine):
- **NEW** `apps/desktop/src-tauri/src/post_meeting/capture_failure.rs` — pure
  classifier + a small JSON sidecar at `<lumen_data_dir>/capture-failures.json`
  (atomic write-then-rename, bounded to 200 entries, **codes only, no transcript
  text / paths / account ids**, so it is safe in a diagnostic bundle).
  Declared as a child module of `post_meeting` specifically to avoid editing
  `main.rs`.
- `post_meeting.rs` — the "no usable lines" literal is now the shared constant
  `capture_failure::NO_USABLE_LINES_ERR` (a test pins both sides together, so a
  reword cannot silently un-diagnose a session); `capture_failure::clear()` on a
  successful pass so a recovered session stops explaining a failure it no longer has.
- `ipc/pipeline.rs` — `run_meeting_followup` and both `generate_summary` error
  paths classify, persist, and put `code` + `reason` on `summary-error`.
- `ipc/recovery.rs` — **cross-boundary edit, flagged**: one additive optional
  field `capture_failure` on `RecoveryStatus`, plus the same classify/persist call
  on the retranscribe failure path. This was the only viable read path: new Tauri
  commands must be registered in `main.rs:560`, which I may not touch.

Frontend (mine):
- **NEW** `apps/desktop/src/lib/captureFailure.ts` (+ `.test.ts`, 11 tests) —
  `explainCaptureFailure`, `RECAP_NEEDS_TRANSCRIPT`, `recoveryFailureMessage`.
  Plan reasons route straight through `userMessageForQuotaReason`.
- **NEW** `apps/desktop/src/hooks/useMeetingRecoveryStatus.ts`.
- **NEW** `apps/desktop/src/components/SessionRecapTab.emptystate.test.tsx` (10 tests).
- `SessionRecapTab.tsx` — honest empty state replacing the impossible CTA;
  `Generate recap` disabled with `aria-describedby`; `summary-error` prefers the
  backend classification; error banner is now `<output aria-live="polite">`.
- `SessionRecoveryAction.tsx` — the dead-end *"See the Recap tab for details"* is
  replaced by the reason itself, in an announced `<output>`.
- `meetingRecovery.ts` — `captureFailure` on the status type.
- `SessionRecapTab.interaction.test.tsx` — its single-slot `listen` mock silently
  kept only the last subscriber; three components now share `summary-error`, so
  it dispatches to all of them. **This mock defect made one of my new assertions
  pass for the wrong reason before I found it.**

### Accessibility — measured, not eyeballed

Contrast computed with WCAG 2.1 relative luminance and correct alpha compositing
(script: `<scratch>/contrast.mjs`), over `--lumen-bg-deep` + `.glass` fill:

| token | dark | midnight | ocean | light |
|---|---:|---:|---:|---:|
| `--lumen-text-primary` | 15.95 | 17.53 | 14.79 | 13.94 |
| `--lumen-text-secondary` | 7.20 | 9.63 | 7.08 | **4.96** |
| `--lumen-text-muted` | **3.82** | **3.80** | **3.66** | **3.00** |
| `--lumen-status-warn-text` on warn bg | 10.97 | 11.81 | 10.65 | 5.65 |
| `--lumen-status-info-text` on info bg | 8.64 | 9.16 | 9.87 | 7.70 |

**`--lumen-text-muted` fails the 4.5:1 body-text minimum in all four themes**
(3.00–3.82:1). `SessionRecoveryAction` was using it for its 11px explanatory copy
and `SessionRecapTab`'s empty-state paragraph likewise; both now use
`--lumen-text-secondary`. The banner/status colours already pass comfortably.
`--lumen-text-secondary` in the **light** theme is the tightest at 4.96:1 —
passing, but with no headroom.

**Announcement:** the empty-state panel, the recap error banner and the recovery
progress/failure lines are `<output aria-live="polite">` (Biome
`useSemanticElements` forbids `role="status"` here). Verified present in the DOM
by the new unit tests; **not** verified with VoiceOver.

**Keyboard: NOT verified, and here is exactly why.** Tab traversal in the running
app (13 steps, `w3/shots/tab-*.png`) never reached any `<button>`. Cause is the
macOS platform default, not this code: `defaults read -g AppleKeyboardUIMode` →
*"does not exist"*, i.e. mode 0 = "Tab moves focus to text boxes and lists only",
and changing a system setting is outside what I may do. What I can state: the app
does define `button:focus-visible { outline: 2px solid … }`
(`index.css:333-338`), so a focused button would show a ring, and this affects
every button in Lumen equally. **Settling it needs one run with Full Keyboard
Access on.**

### Found, NOT fixed (outside my ownership) — exact diffs

**1. Meetings list gives no sign a session is empty** (`pages/SessionsList.tsx`).
Confirmed again this session: `Session-260728-2116-ZGVZ` renders `Done`, `1:07`,
visually identical to healthy rows (`w3/shots/02-search.png`). **No backend work
is needed** — `SessionRow.segmentCount` is already populated by `search_meetings`
(`ipc/meetings.rs:13`) and typed at `hooks/useSessions.ts:12`. Proposed diff at
`SessionsList.tsx:717-729`:

```diff
   const statusPill = isActive ? (
     <span className="lumen-pill lumen-pill-live px-2 py-0.5 text-[10px]">Live</span>
   ) : session.status === 'interrupted' ? (
     <span className="lumen-pill lumen-pill-warn px-2 py-0.5 text-[10px]">Interrupted</span>
+  ) : session.status === 'done' && session.segmentCount === 0 ? (
+    // LUM-0152: `Done` on a session that captured nothing is the list lying by
+    // omission — the user cannot tell which recordings failed without opening
+    // every one. The audio is usually still recoverable, so this is "needs a
+    // transcript", not "broken".
+    <span
+      className="lumen-pill lumen-pill-warn px-2 py-0.5 text-[10px]"
+      title="This session has no transcript. Open it to transcribe from the saved audio."
+    >
+      No transcript
+    </span>
   ) : session.status === 'done' ? (
     <span className="lumen-pill lumen-pill-success px-2 py-0.5 text-[10px]">Done</span>
```

**2. The Transcript tab still does not name the reason**
(`components/LiveTranscript.tsx`, owned by another agent this round). It shows
*"No transcript available"* + the LUM-0151 recovery control, which is fine, but
the Recap tab now says *why* and the Transcript tab does not. Proposed: pass the
already-fetched `captureFailure` through and render
`explainCaptureFailure(...).detail` above the recovery control, importing from
`lib/captureFailure.js`. One-line data dependency — `SessionRecoveryAction`
already holds the status object.

**3. `--lumen-text-muted` is below 4.5:1 in every theme** (`themes.css:135, 319,
474, 648`). I only fixed the two surfaces I own. A repo-wide sweep of
`--lumen-text-muted` on body-size text is a separate ticket; it is used
extensively (14+ hits in `index.css` alone).

### Verification tiers, stated honestly

| claim | tier | evidence |
|---|---|---|
| the specific reason reaches the session view | **running app** | `w3/shots/05-…`, `04-pulse.png`, `w3/app.log` |
| it survives an app restart | **running app** | `w3/shots/07-after-restart-recap.png` + `capture-failures.json` |
| "Create recap" is gone / "Generate recap" disabled on 0 segments | **running app** | `w3/shots/03-…`, `05-…`, `t1.png` |
| unknown branch still reachable and honest | **running app** | `w3/shots/03-after-recap-unknown.png` |
| classification decision table | unit | `cargo test capture_failure` 12/12 |
| copy mapping + no-generic-for-diagnosed | unit | `captureFailure.test.ts` 11/11 |
| DOM structure, aria wiring, disabled state | unit | `SessionRecapTab.emptystate.test.tsx` 10/10 |
| contrast ratios | computed | table above |
| **keyboard reachability** | **NOT VERIFIED** | macOS full keyboard access off; cannot change a system setting |
| **screen-reader announcement** | **NOT VERIFIED** | no VoiceOver run |
| recovery-failure copy on a *real* failed recovery | **NOT VERIFIED** | would require hitting the real Speechmatics batch endpoint (which is separately broken — 422 `config in formData is required`, `apps/api/src/providers/batch.ts:106`); did not spend the owner's vendor quota |

**Suites:** `cargo test` → `test result: ok. 895 passed; 0 failed; 11 ignored`
(read from the `test result:` line, not an exit code).
`vitest --project desktop` → 960 passed / 0 failed / 1 skipped.
`tsc --noEmit` clean. `biome check` clean on every file I touched (the 4 remaining
repo-wide biome errors are in `RecapTemplatePicker.tsx`, `VoiceprintSyncSection.tsx`,
`useVoiceTags.test.tsx`, `ownerMeetingUnknownSpeaker.test.ts` — other agents' files,
untouched by me).

### Caveat worth stating

When the post-meeting error is the generic "no usable lines", the reason is taken
from `cloud::quota::live_block_reason` **read at the moment the failure is
handled** — seconds after the capture attempt that the same predicate gated. It
is a same-instant read of the same gate, not a later inference, and it is only
consulted when the error carries no reason of its own. If the plan preflight is
clean at that moment the record is `no_speech_detected`, not `plan_blocked`.
I did **not** find a way to plumb the original `live-captions-blocked` reason
directly, because `ipc/transcription.rs` and `ipc/recording.rs` are outside my
ownership. **A cleaner follow-up** is for `emit_live_captions_kickoff_failure`
(`ipc/transcription.rs:28-47`) to call
`crate::post_meeting::capture_failure::record()` at the instant it emits, which
would make the record a direct observation instead of a same-moment re-read.

### QA hygiene

`~/.lumen/lumen.db` mtime **still Jul 28 22:33** — never opened by the app or by
me; all QA state lives in the scratchpad QA root. The QA app and the QA API
(port 8787, in-memory store) were both stopped at the end. The vite dev server on
:1420 was already running and was left running. No git state-changing command was
run at any point. Nothing was committed.
