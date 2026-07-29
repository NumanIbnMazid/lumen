# W32 — VoiceOver / screen-reader pass on the running desktop app

Closes (partially) the verification gap deferred at LUM-0152 and again at LUM-0164.
Scope: the two things that can only be observed in a running app —
(1) announcement flooding during live capture, (2) focus behaviour after a speaker correction.

## 0. HONESTY STATEMENT — read before any other line

**VoiceOver was NOT run. No VoiceOver announcement in this document was heard, and none is
simulated or inferred.** Everything below is either a direct read of the **macOS accessibility
tree** (the same tree VoiceOver consumes) or a direct observation of the running UI.

Why VoiceOver was not run, measured not assumed:

| Blocker | Evidence |
| --- | --- |
| VoiceOver has never been configured on this machine | `~/Library/Preferences/com.apple.VoiceOver4/` does not exist; `defaults read com.apple.VoiceOver4/default …` → "domain/default pair does not exist" |
| AppleScript control of VoiceOver is opt-in and is OFF | `SCREnableAppleScript` unset. It is a checkbox in VoiceOver Utility → General. Enabling it means writing a system accessibility preference on the owner's live workstation — a system-settings change I will not make unattended. |
| VoiceOver seizes the whole machine | It takes over global keyboard input and speaks audibly. The owner's own Lumen instance (PID 30279) and his Chrome session were live throughout. Turning VoiceOver on would have disrupted his session and contaminated a shared machine. |
| Announcement *counting* is not programmatically capturable anyway | There is no supported API to read VoiceOver's speech stream. The caption panel is transient on-screen text. "Announcements per minute" could not have been measured even with VoiceOver enabled. |

**What I used instead**, and it is a strong substitute rather than a guess: the AX tree via
`AXUIElementCopyAttributeValue`. WebKit projects ARIA directly into it — `AXARIALive`,
`AXARIAAtomic`, `AXARIARelevant`, and `AXFocusedUIElement`. A screen reader announces a change
**because** a live region is present in this tree; if no live region exists there, no
announcement is produced. So presence/absence of flooding is decidable from this tree.
What is *not* decidable from it: voice, verbosity, and interruption behaviour of a specific
speech engine. Those remain unverified — see §6.

## 1. Build under test

- `git rev-parse HEAD` = **cb3637d2ecaf5386c9dfcc45e4f9dd88570bad49** (`feat/lum-0119-speaker-harness`).
- **The tree was dirty.** 14 modified files + 5 untracked at start, including
  `apps/desktop/src/index.css`, which sibling agents were editing concurrently *during* this run.
- The Rust shell is `apps/desktop/src-tauri/target/debug/lumen` built 2026-07-29 10:54.
- **The frontend was served live from the Vite dev server on `localhost:1420`**, i.e. the working
  tree, not a frozen bundle. UI details below may shift under HMR. Structural findings
  (live regions, focus) were re-checked at the moment each was recorded.
- Run window: 2026-07-29 13:37 → (see §7).

## 2. Data-root isolation — PROVEN, not assumed

`runtime_paths.rs:19-36,93-112` contract, read before relying on it: `lumen_data_dir()` redirects
only under `#[cfg(debug_assertions)]` **and** `LUMEN_TEST_REPLAY` trimming to exactly `"1"`
**and** non-empty `LUMEN_TEST_DATA_DIR`, `LUMEN_TEST_API_TOKEN`, `LUMEN_TEST_API_USER_ID`.
Any missing value falls through to the real `~/.lumen`.

Launched with all four plus `LUMEN_TEST_API_URL` and `LUMEN_TEST_AUDIO_FILE`. The launcher
refuses to exec if any of the four is empty.

**Empirical proof of isolation (stronger than trusting the env contract):**

```
lsof -p 93268 | grep "$HOME/.lumen"                  ->  (no output)
lsof -p 93268 | grep lumen-w32-voroot                ->  7u  <QAROOT>/lumen.db
                                                         8u  <QAROOT>/lumen.db-wal
                                                         9u  <QAROOT>/lumen.db-shm
```

My instance holds **zero** descriptors on the owner's store and created its own fresh DB.
I deliberately did **not** copy the owner's `lumen.db` into the QA root, though the brief
allowed it: an empty root is strictly safer and was sufficient (the app booted into first-run
onboarding). His meetings and identity library were never opened, read, or mutated.

Audio was `.qa-fixtures/generated/librispeech-3speaker-live-20260716.wav` (52.3 s, 3 speakers,
public-domain LibriSpeech) — **not** the owner's meetings.

### 2b. Incidental confirmation of LUM-0162's uncovered half — HIGH

The owner's own `cargo tauri dev` session (PID 30279, started 10:54) was running throughout.
Read-only `lsof` on it:

```
lumen 30279 … 7u REG ~/.lumen/lumen.db
lumen 30279 … 8u REG ~/.lumen/lumen.db-wal
lumen 30279 … 9u REG ~/.lumen/lumen.db-shm
```

This is the LUM-0162 hazard class observed live: the test guard covers `cargo test` only, and
`cargo tauri dev` holds the owner's real meeting store open read-write. Not a new defect — but
it is now *observed* rather than reasoned about, and it is why every step above was
PID-targeted.

## 3. Method / instrument

- `axprobe.swift` — `AXFocusedUIElement` + ancestry; and a full-tree walk reporting every element
  whose `AXARIALive` is present and not `off`.
- `axdrive.swift` — enumerate / `AXPress` / set `AXFocused`, **always addressed to PID 93268**,
  so no action could leak into the owner's instance. Global keystrokes were avoided for driving
  because macOS focus was contended (a second Lumen plus a ChatGPT automation driving Chrome);
  keystrokes were used only for the keyboard-specific test in §5, each behind a
  "frontmost pid must equal 93268" guard.
- Screenshots are **window-id** captures (`screencapture -l5048`), never region captures, so an
  overlapping window cannot be silently photographed instead.

<!-- RESULTS BELOW ARE APPENDED INCREMENTALLY AS EACH LEG COMPLETES -->

---

## 4. Results

Run window 13:37:50 → 14:0x on 2026-07-29. Instance PID 93268, window id 5048 (main),
5049 (Pulse). Screenshots in the session scratchpad `w32-shots/`.

### 4.1 Q1 — Announcement flooding during live capture: **NOT FLOODING. The opposite.**

**Partially verified — read the limitation first.** Live captions never started: the replay
token has no entitlement, so the backend logged
`[recording] live captions blocked: subscription_inactive` (twice) and **zero transcript rows
ever arrived**. I therefore did **not** observe a streaming transcript. Enabling the real
`DEV_LIVE_TEST_TOKEN` path requires restarting the owner's running API server with
`LUMEN_DEV_LIVE_TEST_USER_ID`; I would not restart his services.

What I *did* measure, with a live recording genuinely running (timer counting, speaker
engine active, audio being captured — 29 MB written):

| Moment | AX elements | live regions |
| --- | ---: | ---: |
| Idle Home, pre-record | 240 | **0** |
| Recording, 13:43:46 | 253 | **0** |
| Recording, 13:43:53 | 270 | **0** |
| Recording, 13:44:00 | 270 | **0** |
| Recording, 13:44:07 | 270 | **0** |
| After Stop (session detail) | 260 | **2** |
| Transcript tab, 6 rows rendered | 309 | **0** |

**Answer: flooding is not the risk; silence is.** Throughout live capture the entire
application exposed **zero** `aria-live` regions, while the UI was demonstrably re-rendering
(240→270 elements). Live regions *do* exist elsewhere in the app — two appeared the moment
recording stopped (`role=status`, `aria-live=polite`, `atomic=1`: "Live captions need an active
Lumen plan…" and "Session has no transcript"). So the mechanism is present and used correctly
in post-meeting surfaces and simply absent from the capture surfaces. **W28 F5 is CONFIRMED in
the running app**, and confirmed as a container-level absence — an `aria-live` container would
appear in the AX tree even with no rows in it, and none did.

Still unverified: per-row announcement behaviour with rows actually streaming. If a live region
is later added, the flooding question genuinely reopens — partial-then-final row churn is
exactly the pattern that turns `aria-live="polite"` into an unusable firehose. **Do not close
that question on the strength of this document.**

### 4.2 Q2 — Focus after a speaker correction: **F7 was right about HEAD; a working-tree fix lands it, with one residual**

**Critical caveat on what I tested.** `apps/desktop/src/components/SpeakerQuickPicker.tsx` was
**modified in the working tree during my run** by a sibling agent (`git status` → ` M`). I did
**not** test HEAD. The uncommitted diff (+81/−1) adds exactly what W28 F7 said was missing:

```
+    node.setAttribute('aria-live', 'polite');
+  // Restore focus on unmount — the ONLY way this popover ever leaves the …
+        trigger.focus({ preventScroll: true });
-        onKeyDown={(e) => e.stopPropagation()}
+          if (e.key === 'Escape') return;          // Escape must keep bubbling
+          e.stopPropagation();
```

So **W28 F7 stands as an accurate description of HEAD cb3637d.** What I verified is that the
unlanded fix works. Observed:

| Path | Picker closes | Focus afterwards | Tab preserved |
| --- | --- | --- | --- |
| Escape | yes (2 → 0 elements) | **restored to trigger** `[76] "Speaker 1. Change speaker"` | yes |
| Assign existing speaker (no-op, same speaker) | yes | **restored to trigger** | yes |
| "Mark unidentified" → `manual_sentence_reset` | yes | **restored to trigger**, relabelled `"Unknown speaker. Change speaker"` | yes |
| **Typed a name + Enter → `manual_sentence_assign_new_name`** | yes | **DUMPED to `<body>` — nothing focused** | **NO — view jumped Transcript → Recap** |

Escape is **not** swallowed, and focus **is** restored — F7 claims 1 and 2 are fixed. Success
**is** announced: a real live region appears with
`id=lumen-speaker-picker-live-region`, `role=status`, `aria-live=polite`, `atomic=1`,
content **"Speaker corrected."** — F7 claim 3 is fixed.

**Residual defect (n=1, and I explicitly disconfirmed my own first hypothesis before landing
on this).** I first assumed *any* row re-render broke the restore; the "Mark unidentified" case
refuted that — it re-renders the row and still restores focus. The one path that failed is
**creating a new speaker by typing a name**: it remounts the session view, resetting the tab
from Transcript back to Recap and dropping focus to `<body>` (screenshot `11-after-correction.png`).
For a screen-reader user that is the worst of both: silently teleported to a different tab, no
focus position, and the only announcement is the generic "Speaker corrected." which says
nothing about the view change. **Observed once. Worth a ticket, but re-measure before quoting.**

Two further observations on that same path, both n=1:
- Typing `Speaker 2` (a name that already exists) and pressing Enter **created a duplicate
  speaker** rather than matching the existing one — reason `manual_sentence_assign_new_name`,
  and the session header then showed speaker chips `1 2 3 2`.
- With a genuinely novel name typed (`Dana Whitfield`), the option list did **not** filter — it
  still exposed `Speaker 1/2/3` — and **no "create this speaker" option was exposed in the AX
  tree at all**. Enter did nothing. So the new-name path is not reliably operable by keyboard,
  and is invisible to a screen reader. Commit-on-Enter was inconsistent across attempts.

### 4.3 Q3 — Keyboard-only record → stop → recap: **stop CONFIRMED reachable; F6's headline is right, and now quantified**

Completed record → stop → session-detail **entirely by keyboard** (Return on a Tab-focused
control), so "a user cannot stop a recording without a mouse" is **REFUTED** — as W28 F6 itself
already said. What is confirmed, and now measured:

- **No shortcut, and nothing in the menu bar.** Enumerated every menu of the running app: the
  menu bar is the stock Tauri/macOS default — `Lumen / File / Edit / View / Window` — with
  **no Recording menu, no Stop item, and no app command of any kind**. Not even ⌘N for start is
  menu-discoverable. There is no discoverable keyboard route to stop.
- **No initial focus.** Before I forced it, **no element in the app carried `AXFocused`** — the
  AX-level signature of `document.activeElement === <body>`. Confirms F6.
- **Measured tab order of the Pulse window** (8 stops, cycling):

  ```
  1 Dismiss plan notice → 2 Details → 3 Captions → 4 «NOTHING FOCUSED»
  → 5 Mute microphone → 6 Pause recording → 7 Stop recording → 8 Minimize Pulse → wraps
  ```

  **Stop is the 7th of 8 tab stops**, and step 4 is a stop where no AX element reports focus at
  all — a silent gap in the cycle. So: reachable, but seven blind Tabs through an unlabelled
  dead stop, with no announced starting position.
- **Focus IS dropped on activation.** Immediately after Return on Stop, no element carried
  `AXFocused` — F6's `disabled={isStopping}` prediction **CONFIRMED**.
- Control labelling is **good**: `Mute microphone`, `Pause recording`, `Stop recording`,
  `Minimize Pulse` all carry proper accessible names, as do transcript rows
  (`"Speaker 1. Change speaker"`, `"Export an audio clip of this moment"`) and the picker
  (`"Who spoke this line?"`, group `"Suggested speakers"`). Tabs expose correct selected state.
- **The recap leg could not be completed** — `meeting follow-up skipped (plan): subscription_inactive`.
  That is an entitlement limit, **not** an accessibility finding.

### 4.4 New finding — the Pulse caption panel claims to be listening when captions are blocked

**Honesty/auditor defect, HIGH.** Backend logged `live captions blocked: subscription_inactive`
at 13:43:21 and never started captions. Yet at 13:48 the Pulse caption panel showed a green
status dot, a **"Live"** badge, and:

> "Listening…" / "Captions appear after a few seconds of speech."

That is the same state the panel shows when captions are genuinely working. The earlier
plan-gate notice had disappeared by then, leaving no correction on screen
(`05-stop-focused.png`). A screen-reader user has no way at all to tell — the panel is not a
live region, so nothing is announced either way.

To the app's credit, the **post-meeting** surface is honest: "Live captions were blocked for
this session", with the reason and a "Transcribe from saved audio" affordance
(`06-after-stop.png`). The defect is confined to the in-capture panel.

### 4.5 Minor

- Every transcript row exposes a bare `":"` as its own `AXStaticText` node between speaker name
  and text — pure verbosity noise for a screen reader, 1 extra stop per row.
- The `"Speaker corrected."` live region persists in the DOM after the picker closes and is
  never cleared, so its content is stale between corrections. It also never names the speaker or
  the value, so five corrections produce five identical announcements.

## 5. Safety ledger

| Check | Value |
| --- | --- |
| `md5 -q ~/.lumen/lumen.db` BEFORE (13:32) | `f65fdb9dc12c6d2c53f83c46745e8231` |
| `md5 -q ~/.lumen/lumen.db` AFTER (14:0x) | `f65fdb9dc12c6d2c53f83c46745e8231` ✅ identical |
| `lsof` on my PID vs `~/.lumen`, start and end | **empty both times** — never opened |
| `~/.lumen` files touched since 13:37 | `lumen.db-wal`, `cloud_platform_cache.json` — **the owner's** app (PID 30279), which holds 5 descriptors there; mine held 0 |
| Owner's app | left running, untouched |
| Git | read-only throughout; no state-changing command run |
| Source files | none edited |
| Cleanup | my instance stopped by exact validated PID 93268; no pattern-kill |

## 6. What remains UNVERIFIED

1. **Actual VoiceOver speech.** Nothing was heard. Verbosity, interruption and rotor behaviour
   are untested. Needs a human with VoiceOver on, or a machine where enabling it is acceptable.
2. **Announcement rate with rows genuinely streaming** — the headline question. Requires a
   working entitlement. My run had zero rows.
3. Whether the Transcript→Recap tab jump + focus dump reproduces (n=1).
4. Whether the duplicate-speaker creation on an exact-name match reproduces (n=1).
5. The `SpeakerQuickPicker` fix I verified is **uncommitted**. If it is reverted or reworked,
   every §4.2 result is void.
6. F1/F3 contrast numbers — not re-measured here; the focus ring was visibly present on the
   Stop button (`05-stop-focused.png`) but I did not compute a ratio.
