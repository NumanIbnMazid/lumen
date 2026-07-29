# W38 — LUM-0164 live-region rate measurement + Pulse focus/menu-bar round (session 8)

**Status:** IN PROGRESS — this file is written incrementally as each leg completes. If it ends
mid-section, that leg did not finish.

**Branch:** `feat/lum-0119-speaker-harness`, HEAD `cb3637d`. `main` is `95b44b8`; HEAD is not a
descendant; nothing merged. Git used **read-only** throughout.

**Predecessors read before deriving anything:** `session7/W28-a11y.md` (measurement),
`session7/W29-a11y-colour-fixes.md` (colour half), `session7/W30-a11y-interaction-fixes.md`
(interaction half), `session7/W32-voiceover-pass.md` (AX-tree pass on the running app),
and the ticket `desktop-quality/LUM-0164-*`.

**File-ownership constraint honoured:** a sibling agent owns the **Pulse capture-status region**
(green dot / "Live" badge / "Listening…" string) and owns adding `aria-live` to that region.
Nothing in that component is edited here. Anything this round needs there is written up as a
proposed diff only.

## Scope (four items, ranked)

1. Announcing new transcript content to a screen reader (WCAG 4.1.3) — **measure the commit rate
   first**, then design to it.
2. Focus destroyed when the user creates a speaker by name — the **remount** is the defect.
3. Pulse tab order + initial focus.
4. Menu bar is stock Tauri default with no app commands.

---

---

# Item 1 — the commit rate, measured before anything was designed

## 1.1 Data source and why it is the owner's real meetings (evidence tier 1)

`~/.lumen/lumen.db` was **copied** to the session scratchpad and every query ran against the copy
with `sqlite3 … mode=ro`. The owner's store was never opened by any tool of mine.

| Safety check | Value |
| --- | --- |
| `md5 -q ~/.lumen/lumen.db` at 14:09, before the copy | `f65fdb9dc12c6d2c53f83c46745e8231` |
| `md5 -q ~/.lumen/lumen.db` immediately after the copy | `f65fdb9dc12c6d2c53f83c46745e8231` — identical |
| `md5 -q ~/.lumen/lumen.db` at 14:29 | `77af9dc742abe7cf52a53aec60693ccf` — **CHANGED, not by me** |
| Commands I ran against that path, in total | `cp`, `md5`, `ls`, `lsof`. No write, no open in a writable mode, no `sqlite3` against it |

**The md5 change is explained, not waved away, because a wrong explanation here would be the worst
kind of error in this file.** At 14:29 `lsof ~/.lumen/lumen.db` showed a `lumen` process,
**PID 67077**, holding it read-write. That process is not mine — I never launched the app. Between
14:09 and 14:29 the WAL went from 3.11 MB to 169 KB while `lumen.db`'s mtime advanced: that is a
**WAL checkpoint**, which rewrites the main database file and therefore its digest, with no
logical change attributable to me. By the time I tried to read that PID's command line it had
already exited.

**The likely cause is worth recording as its own hazard.** I edited two Rust files
(`main.rs`, `app_menu.rs`) shortly before. If a `cargo tauri dev` watch session is running — and
`W32-voiceover-pass.md` §2b recorded exactly that, holding five descriptors on the owner's real
`~/.lumen` — then **editing Rust source in this tree rebuilds and relaunches the owner's live app
against the owner's real data root.** That is the LUM-0162 hazard class arriving through a door
nobody has documented: not `cargo test`, but *any source edit*. It also means **an md5 ledger over
`~/.lumen/lumen.db` is not a usable safety instrument in a session where a dev watch is running**,
because the digest moves for reasons unrelated to the agent. The usable evidence is the command
list above plus "no process of mine ever held a descriptor on it", which is what I can actually
support.

My separate `cargo test` isolation root (`scratchpad/cargo-root/`) is **empty** after the run,
consistent with the three tests I ran being pure and touching no database at all.

Corpus: **95,187 transcript segments across 238 meetings**, spanning 2026-05 → 2026-07.

## 1.2 Why `created_at` is the correct clock (this is load-bearing — check it before reusing)

`apps/desktop/src-tauri/src/live_transcript_buffer.rs:1114` stamps `let now = now_ms();` inside
`push_final_segment_with_lexical_evidence`, and `:1147` writes it as the row's `created_at`. That
function is called **at the moment a vendor FINAL arrives** — i.e. the instant a committed line
becomes visible. `snapshot_row` (`:1764-1777`) copies that value verbatim into the SQLite row at
flush. So *consecutive `created_at` deltas inside one meeting are literally the wall-clock gaps
between committed lines landing in the UI.* The file header's "flushed to SQLite once when
recording finalizes" describes the *write*, not the *stamp* — reading only the header would have
led to discarding the right clock.

Batch-transcribed meetings must be excluded: `batch_transcript_persist.rs:159` stamps
`created_at: now` for the whole batch, collapsing a meeting to one instant. Discriminator used,
and it is empirical rather than assumed — per meeting,
`ratio = (max(created_at) − min(created_at)) / (max(end_ms) − min(start_ms))`:

```
ratio percentiles over all meetings >=10 segments:
p1=0.000  p5=0.000  p10=0.000  p25=0.931  p50=0.983  p75=0.996  p90=1.001  p95=1.113  p99=1.785
```

The distribution is cleanly bimodal at 0 and 1 — there is no population in between to misclassify.
Live = `0.5 <= ratio <= 2.0` → **185 meetings, 90,608 segments, 90,423 inter-arrival samples**.
Batch = `ratio < 0.10` → 27 meetings, excluded. 1 ambiguous, 25 too short.

## 1.3 The rate — distribution, not a mean

### (a) Segment arrivals (what an `aria-live` container actually observes)

Gap between consecutive committed **segments**, 90,423 samples:

| p1 | p5 | p10 | p25 | **p50** | p75 | p90 | p95 | p99 | p99.9 | max |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 109 ms | 298 | 330 | 354 | **380 ms** | 733 | 2007 | 2153 | 6633 | 18420 | 978968 |

Histogram — **57.8% of all gaps fall in 0.25–0.5 s**:

```
   0-0.1s      847   0.9%      1-2s     8318   9.2%
 0.1-0.25s    1384   1.5%      2-5s     7590   8.4%
 0.25-0.5s   52284  57.8%     5-10s     1285   1.4%
    0.5-1s   18393  20.3%      >10s      322   0.4%
```

Per meeting: **p50 = 95.5 segments/min**, p90 = 124.9, p99 = 139.3, max 142.7.
Worst single 60 s window anywhere in the corpus: **145**. Worst 10 s window: **29**.

### (b) The unit is not the segment — it is the rendered ROW, and the difference is the whole design

`lib/transcript.ts` does **not** render one row per segment. `shouldStartNewTurn` (`:22-32`) opens
a new row only when the speaker id changes, or the same speaker resumes after a **media-time** gap
> `LIVE_TURN_PAUSE_MS` = 1500 ms (`:19`), or the turn has reached `LIVE_TURN_MAX_CHARS` = 360
(`:20`) at a sentence end. Otherwise the segment is **concatenated into the existing last row**
(`:126-143`, `:188-200`).

Re-running the same corpus through those exact rules:

| | value |
| --- | --- |
| rendered rows (183 live meetings) | 9,242 |
| **segments absorbed per rendered row** | p10 = 1.9, **p50 = 10.8**, p90 = 31.6, p99 = 54.4, max 56.2 |
| gap between **new rows** | p25 = 2.0 s, **p50 = 5.0 s**, p75 = 10.8 s, p90 = 22.1 s, p99 = 41.8 s |
| **new rows per minute** | p5 = 2.7, p25 = 4.5, **p50 = 6.4**, p90 = 9.6, p95 = 10.8, p99 = 15.6, **max 20.4** |
| words in a finished row | p10 = 1, p25 = 2, **p50 = 9**, p75 = 27, p90 = 61, p99 = 111 |
| worst 60 s window — **new rows** | p50 = 8, p90 = 16, p99 = 23, **max 27** |
| worst 60 s window — **text mutations** | p50 = 47, p90 = 137, p99 = 143, **max 145** |

So one node in the transcript is mutated a median of **10.8 times** before it is finished.
`aria-live`'s default `aria-relevant="additions text"` fires on additions **and** on text changes
inside existing nodes. **An `aria-live` attribute placed on the transcript container therefore
produces the 145/min figure, not the 27/min one.** That is the trap, and it is why "just add
`aria-live` to the list" is the wrong fix even though it is the obvious one.

### (c) Segment granularity is dominated by a 1-word-per-segment vendor mode

| population | meetings | segments | words/segment p50 | chars/segment p50 | date span |
|---|---:|---:|---:|---:|---|
| ≥60 seg/min | 100 | 79,437 | **1** | 6 | 2026-06 … 2026-07 |
| <60 seg/min | 85 | 11,171 | 6 | 30 | 2026-07 |

Across all live meetings: **90.7% of segments are ≤3 words; the median is 1 word.** A per-segment
live region would speak isolated single words at 2.6 per second.

### (d) The polite queue provably diverges — this is arithmetic, not an opinion

Model: VoiceOver default ≈ 200 wpm = 3.33 words/s, plus 0.35 s per-utterance turnaround. Required
speech-seconds per elapsed second, per meeting:

| trigger | p10 | p50 | p90 | p99 | max | meetings that diverge (>1.0) |
|---|---:|---:|---:|---:|---:|---|
| **per segment** | 0.71 | **1.13** | 1.60 | 1.67 | 1.87 | **86 / 141** |
| per finished row | 0.62 | 0.82 | 0.92 | 1.01 | 1.05 | 2 / 141 |

Above 1.0 the queue can never drain: the user falls further behind for the whole meeting and — the
part that matters — the polite queue is **shared with every other announcement in the app**, so a
capture failure, an error, or a speaker correction queues *behind* the backlog. That is the
concrete form of "worse than silence".

### (e) Candidate designs, each costed on the same corpus

announcements per minute, per meeting:

| design | p50 | p90 | p99 | max |
|---|---:|---:|---:|---:|
| per segment (naive `aria-live` on the container) | **95.5** | 124.9 | 139.3 | **142.7** |
| per finished row | 6.4 | 9.6 | 15.6 | 20.4 |
| speaker-change only | 5.0 | 9.0 | 15.6 | 20.4 |
| throttle 5 s | 11.0 | 12.2 | 13.4 | 14.0 |
| throttle 10 s | 5.9 | 6.5 | 8.0 | 8.1 |
| throttle 30 s | 2.1 | 2.8 | 4.0 | 6.5 |
| idle-settle 2 s | 4.7 | 21.1 | 27.2 | 28.6 |
| state transition, 15 s stall threshold | **0.00** | 0.66 | 2.24 | 2.70 |
| state transition, 20 s stall threshold | **0.00** | 0.28 | 1.65 | 2.01 |

### (f) The silence before the first line — the strongest single argument for announcing at all

Time from `meeting.started_at` to the **first** committed line, 179 live meetings:

| p5 | p10 | p25 | **p50** | p75 | p90 | p95 | p99 | max |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 4.2 s | 4.4 s | 4.8 s | **7.1 s** | 10.0 s | 17.1 s | 21.2 s | 40.8 s | **98.4 s** |

**65.4% of sessions wait more than 5 s. 24.6% wait more than 10 s. 1.7% wait more than 30 s.**
A screen-reader user currently gets **nothing at all** during that window — W32 measured zero live
regions on every capture surface across a whole recording. This is the honesty failure, and it is
what the live region has to fix.

**Side finding (not fixed here — file ownership).** `LiveTranscript.tsx:1167` tells the user
"First words appear after ~2 s of speech." Measured against 179 real sessions that is wrong for
**65.4%** of them and off by 5x at p90. Filed separately; proposed diff in §5.

## 1.4 Design chosen, and why the measurement forces it

**Announce state transitions on a dedicated, tiny node. Never announce transcript content, and
never put `aria-live` on the transcript container.**

Ruled out, each on a measured ground rather than taste:

1. **Per-segment / container-level `aria-live`** — 95.5 announcements/min at p50, 145 in the worst
   minute, 90.7% of them ≤3 words, median 1 word, and the queue diverges in 86/141 meetings. Not a
   judgement call; it cannot work.
2. **Per-finished-row content** — 6.4/min is a survivable *rate*, but the p90 row is 61 words and
   the p99 is 111 words, which take 18 s and 33 s to speak. During a 33 s utterance the meeting
   produces another 3–5 rows. It converts a real-time surface into one that is permanently and
   unboundedly behind, and it reads the meeting back to a user who is *hearing the meeting*.
   Speech is serial and exclusive; sight is parallel. Parity is not "announce as often as the eye
   can glance".
3. **Speaker-change as the trigger** — cheap (5.0/min p50) but **dishonest here**. LUM-0161 exists
   because short-row attribution is measured at 0–20% correct, and the measurement above shows
   p10/p25 of a rendered row is 1–2 words, i.e. exactly the short-row population. Announcing
   "Speaker 2:" on rows that are 20% correct makes the screen reader the most confidently wrong
   surface in the product. Rejected on LUM-0161's evidence, not on cadence.
4. **A periodic "N lines" heartbeat** — a 30 s floor is only 2/min, but over a 60-minute meeting
   that is 120 recurring announcements carrying no new information. The count belongs on a node the
   user can *query*, not one that *pushes*.
5. **A text-absence stall detector** — tempting, and rejected. No segments arrive when nobody is
   speaking, so "no new line for 20 s" fires on ordinary silence and would be a false alarm. The
   honest stall signal is capture/stream health (`TranscriptStreamEvidence`,
   `degradation_signals`, arrival-lag in `live_transcript_buffer.rs:690`), which lives in the
   **capture-status region owned by the sibling agent this round**. Written up in §5 as a proposal
   rather than implemented, per the ownership rule.

What ships (§2): one `<output aria-live="polite">` that is empty except at transitions, plus an
on-demand queryable status. Measured cost: **2–4 announcements per meeting**, independent of
meeting length, leaving the polite queue free for the announcements that must be heard.


## 1.5 What shipped for item 1

New files:

- `apps/desktop/src/lib/liveTranscriptAnnouncer.ts` — pure transition function
  `nextLiveTranscriptAnnouncement()` plus `liveTranscriptStatusLabel()`. All the measurement and
  the honesty rules are in the module doc so the next reader does not have to find this handoff.
- `apps/desktop/src/lib/liveTranscriptAnnouncer.test.ts` — 14 cases.
- `apps/desktop/src/components/LiveTranscriptAnnouncer.tsx` — the `<output aria-live="polite">`.

Changed:

- `apps/desktop/src/components/LiveTranscript.tsx` — mounts the announcer unconditionally at the
  top of the shell, and gives the existing "N lines" chip an `aria-label` so it is queryable.

### The two structural decisions that carry the fix

1. **The live region is a separate node, never the transcript container.** This is the whole
   difference between 3 announcements a meeting and 145 in a minute. Putting `aria-live` on the
   list is the obvious move and it is the defect.
2. **The node is mounted unconditionally, not rendered when a message exists.** A live region has
   to be in the accessibility tree *before* its content changes or the change is not observed as
   an update. `{message && <output>…}` announces nothing, and would test green against an
   "attribute is present" assertion.

### What it announces, and the measured cost

| trigger | message | fires |
| --- | --- | --- |
| first evidence (a committed row or an in-flight partial) | `Live transcript started.` | once |
| elapsed 1 / 5 / 15 / 30 / 60 min, then hourly | `Live transcript, N lines.` | bounded |
| same, but no new row since the previous milestone | `Live transcript: no new lines in the last X minutes.` | anomaly only |
| capture ends | `Live transcript ended. N lines.` | once |

Replayed over the 185-meeting corpus: **p50 = 3, p75 = 4, p90 = 5, p99 = 6, max 7 announcements
for an entire meeting.** The stall branch fired **0 times in 185 meetings**, so it is an anomaly
signal with a measured zero false-positive rate on real data — not a text-absence heuristic that
would fire on ordinary silence.

Deliberately not mounted in the Pulse webview: Pulse is a separate JS realm with its own copy of
this state, so mounting it there would announce every transition twice for a user with both
windows open. This is the same realm-separation hazard the review brief calls out.

---

# Item 3 — Pulse tab order and initial focus

## 3.1 The "Stop is the 7th of 8 tab stops" figure is an artefact — corrected

W32 §4.3 reported the Pulse tab cycle as:

```
1 Dismiss plan notice → 2 Details → 3 Captions → 4 «NOTHING FOCUSED»
→ 5 Mute → 6 Pause → 7 Stop → 8 Minimize → wraps
```

and concluded "Stop is the 7th of 8 tab stops". **That ordering is a rotation of the real one,
recorded from wherever their Tab cycle happened to start.** Determined from source, and the
determination is decidable because there is nothing that could reorder it:

- `grep -c tabIndex apps/desktop/src/windows/Pulse.tsx` → **0**. No positive `tabindex` anywhere,
  so DOM order is tab order.
- No CSS `order` property exists anywhere in `index.css` (every `order` grep hit is `border:`),
  so flex reordering cannot be moving the visual sequence away from the DOM sequence either.

Actual DOM order in `Pulse.tsx`:

| # | control | line |
| ---: | --- | ---: |
| 1 | Mute / Unmute microphone | ~505 |
| 2 | Pause / Resume recording | ~513 |
| **3** | **Stop recording** | **~520** |
| 4 | Minimize Pulse | ~530 |
| 5 | Dismiss error (conditional) | ~608 |
| 6–7 | Capture system audio / mic-mute-privacy checkboxes (conditional) | ~664, ~683 |
| 8 | Dismiss plan notice (conditional) | ~708 |
| 9 | Details | ~719 |
| 10 | Captions | ~738 |

**Stop is the 3rd tab stop, not the 7th**, and the transport group is first. Their step 4
"NOTHING FOCUSED" is the wrap point through the webview's own chrome, which is where the rotation
comes from. Recorded because a future round should not spend effort reordering a list that is
already correct — and because "measure it, then check whether the measurement means what it
looks like" is the point.

## 3.2 What was actually wrong, and what shipped

The real defect in W32's observation is the other half: **nothing carries focus on arrival**. No
element in the Pulse webview reported `AXFocused` before they forced it — the accessibility-tree
signature of `document.activeElement === <body>`. So the user Tabs blind into an unfamiliar
window with no announced position, and Pulse is a **separate webview and therefore a separate
document** with, until now, no landmark and no heading at all (W28 §5 flagged the heading gap and
did not assess it).

`apps/desktop/src/windows/Pulse.tsx`:

- The shell `<div>` is now `<main tabIndex={-1} aria-label="Lumen recording controls">`.
  `<main>` rather than `role="main"` per biome `useSemanticElements`; it gives the document its
  first landmark and an accessible name at the same time. `tabIndex={-1}` makes it
  programmatically focusable **without adding a tab stop**.
- A new effect focuses it once per live session. Keyed on the session going live, **not on mount**,
  because Pulse is preloaded hidden at app startup (`ipc/recording.rs:566-567` builds it with
  `visible=false`) — a mount-time focus would fire into an invisible window and be lost. Guarded
  three ways so it can never steal focus: only when this webview has OS focus, only when nothing
  in the document is focused yet, and once per session via a ref latch so a re-render mid-meeting
  cannot yank focus off a control the user has already Tabbed to.
- `shellRef` retyped `HTMLDivElement` → `HTMLElement`; `collapsedShellContentHeight` already takes
  `HTMLElement` (`Pulse.tsx:42`), so the three existing measurement call sites are unaffected.

**Checked rather than assumed:** the global focus baseline (`index.css:341+`) covers
`[tabindex]`, which would have painted a 2 px accent ring around the entire HUD on every
programmatic focus. It is scoped to `:focus-visible`, which a programmatic focus on a container
does not match — so this orients a screen reader without a visual side effect. Had that rule been
plain `:focus`, this fix would have needed a different shape.

## 3.3 The keyboard route to Stop — solved in item 4, not here

W32's stronger finding was "no shortcut, and nothing in the menu bar… there is no discoverable
keyboard route to stop". A webview-local `keydown` handler in Pulse would have been the cheap fix
and the wrong one: it would be a fourth place shortcuts live, invisible, and it would collide with
the menu accelerators added in item 4. Stop now has `⌘.` in the **Recording** menu, which macOS
delivers app-wide — so it works from Pulse without Pulse knowing anything about it.

## 3.4 Not touched — capture-status region (file ownership)

`PulseCaptureProgress.tsx` is already an `<output aria-live="polite">` and is the sibling agent's
file this round. Nothing in it, in `lib/captureProgress.ts`, or in the "Listening…" empty state was
edited. Two observations handed over rather than acted on:

1. `Pulse.tsx` lines 622–623 carry a double blank line that `biome check` flags as a formatting
   diff. It is inside the sibling's in-flight `PulseCaptureProgress` edit, not mine, and running
   `biome check --write` on the file would have reformatted their work mid-edit. Left alone
   deliberately.
2. At the time of writing, `tsc --noEmit` reports errors in `PulseCaptureProgress.tsx`,
   `hooks/useRecording.ts` and `lib/captureProgress.test.ts` — all sibling in-flight files, none
   touched by this round. Every file this round changed typechecks clean.

---

# Item 4 — the application menu

## 4.1 What was there

Nothing. `grep -rniE 'menu|tray'` across the whole Rust tree returns **13 hits, all the substring
`stray`**. No `Menu`, `MenuBuilder`, `SubmenuBuilder`, `PredefinedMenuItem`, `set_menu`,
`on_menu_event`, or tray anywhere. The frontend never imports `@tauri-apps/api/menu` either. The
app ran on Tauri's stock default menu, which W32 §4.3 confirmed by enumerating it in the running
app.

The knock-on that matters: `useKeyboardShortcuts.ts` is mounted **only** in `windows/Main.tsx`
(`App.tsx:65-72` routes `pulse`/`overlay` to different trees), so every shortcut it bound was dead
in the Pulse webview — the window the user is looking at while recording. There was no keyboard
route to Stop from there at all.

## 4.2 What shipped

`apps/desktop/src-tauri/src/app_menu.rs` (new), `main.rs` (`mod app_menu;` + `set_menu` /
`on_menu_event` in `setup` after `app.manage(db.clone())`), and
`apps/desktop/src/hooks/useKeyboardShortcuts.ts` (rewritten).

| menu | items |
| --- | --- |
| **Lumen** | About · Settings ⌘, · Services · Hide / Hide Others / Show All · **Quit ⌘Q (custom)** |
| **Recording** | New Recording ⌘N · **Stop Recording ⌘.** · Pause / Resume ⌘⇧P · Show Recording Window ⌘⌥P |
| **Edit** | Undo · Redo · Cut · Copy · Paste · Select All |
| **View** | Live ⌘1 · Meetings ⌘2 · Speakers ⌘3 · Automations ⌘4 · Settings · Full Screen |
| **Window** | Minimize · Zoom · Bring All to Front · Close |
| **Help** | Reveal Log Folder |

### Three decisions that are the actual content of this item

**1. Quit is a custom item, not `PredefinedMenuItem::quit` — and this one is a data-loss bug
avoided rather than a style preference.** `main.rs` intercepts the main window's `CloseRequested`,
calls `api.prevent_close()`, hides the window and runs `flush_with_deadline(db, 3s)` before
`app_exit.exit(0)`, so a user who quits right after a meeting still gets the recording uploaded.
The predefined quit item terminates the process directly and would have **silently skipped that
flush** — losing an upload on the single most ordinary action a user takes. `menu:quit` closes the
main window instead and lets the existing interceptor do its job, falling back to `app.exit(0)`
only if that window is gone. A unit test guards that quit is never delegated to the frontend.

**2. The Edit menu is load-bearing, not filler.** Installing a custom menu **replaces** the stock
one. Without explicit undo/redo/cut/copy/paste/select-all, ⌘Z/⌘X/⌘C/⌘V/⌘A stop working in every
text field in the app — the rename fields, the assistant composer, the search box. This is the
classic way a "add a menu bar" change ships a regression.

**3. `useKeyboardShortcuts.ts` had to be *converted*, not extended.** macOS delivers menu
accelerators app-wide. Leaving the old `keydown` listener alongside the menu would double-fire
every accelerator, and **a doubled ⌘N is two `start_recording` calls**. The hook is now a
`menu-navigate` / `menu-command` listener. Rust never invokes the recording commands itself:
`useRecording` is a module-scope singleton store, and calling the IPC behind its back would leave
the UI's status out of sync with the recorder.

Fixed in passing: **⌘3 used to navigate to `/settings`, duplicating ⌘,**, while `/voices-library`
and `/automations` had no shortcut at all. ⌘3 is now Speakers, ⌘4 Automations.

### What was deliberately left out

- **"Search Meetings… ⌘F".** The search field lives inside the Meetings page and nothing in the
  menu layer can focus it, so the item would navigate and then stop — a control that does not do
  what its label says. That is exactly W28 F11's defect class, and shipping it to look complete
  would have been worse than its absence.
- **Export.** `export_transcript` / `export_summary` need a selected meeting; a top-level item
  would be inert most of the time.
- **Menu enablement mirrored from recording state.** Items stay enabled and the frontend guards on
  the authoritative `status`. Mirroring would create a second source of truth that can go stale.

`⌘.` for Stop: the macOS idiom for stop/cancel, and unused here. `⌘⇧S` was rejected — stopping a
recording is consequential and should not sit on a chord whose muscle memory is "save".
