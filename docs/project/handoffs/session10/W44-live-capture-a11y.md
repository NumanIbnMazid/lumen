# W44 — Announcing live capture to a screen reader (LUM-0164, session 10)

**Status:** written incrementally as each leg lands. If it ends mid-section, that leg did not finish.

**Branch:** `feat/lum-0119-speaker-harness`, HEAD `cb3637d`. Git used read-only throughout
(`status`/`diff`/`log` only). No file under `src-tauri/` touched. `~/.lumen` never opened.
No server bound. The app was never launched.

**Read before deriving anything:** `desktop-quality/LUM-0164-live-transcript-a11y-contrast-and-missing-aria-live.md`,
`session8/W38-a11y-interaction.md` (the rate measurement — reused, not re-derived),
`session9/W40-pulse-honest-state.md` (LUM-0174's state machine, which this announces from).

---

## 1. What was actually broken (three separate defects, not one)

The observation to act on: **zero `aria-live` regions on any capture surface for an entire real
recording**; the a11y tree grew 240 → 253 → 270 nodes during capture and the first two live
regions appeared only at the instant recording stopped. Reading the tree explains all three
halves of that, and they need different fixes.

### F1 — nothing announces that capture *started*

`lib/liveTranscriptAnnouncer.ts:159-173` is deliberately silent until `hasEvidence` — a committed
row or an in-flight partial:

```ts
if (!state.started) {
  // Deliberately silent until there is evidence. Announcing at the moment the
  // user pressed record would be announcing an intention, not a fact […]
  if (!hasEvidence) return { message: null, state };
```

Two consequences, both measured:

- W38 §1.3(f), 179 real sessions: median wait from `started_at` to the first committed line is
  **7.1 s**, p90 **17.1 s**, p99 **40.8 s**, max **98.4 s**. 65.4% of sessions wait more than 5 s.
  For that whole window a screen-reader user is told nothing.
- If captions never arrive — refused plan, dead vendor, silent room — it is silent **for the whole
  meeting**. That is precisely the run this finding came from ("captions never started in that
  run"), and it is why the count was zero rather than merely late.

The reasoning in that comment conflates two different facts. `status === 'recording'` is not an
intention: it is set from the backend's confirmed start (`useRecording.ts:719-728`) and is the same
fact the running timer already renders for sighted users. What *would* be an intention is "captions
are coming". So the correct rule is **announce capture, never promise captions** — which is exactly
what `lib/captureProgress.ts` already models and nothing was announcing.

### F2 — the Pulse strip's live region is created in the same tick as its first content

`components/PulseCaptureProgress.tsx:65`:

```tsx
if (state.kind === 'inactive') return null;
```

`inactive` is every non-live status (`captureProgress.ts:111`), so at idle → recording the
`<output aria-live="polite">` is **inserted already containing** "Listening… Captions appear after a
few seconds of speech." A live region has to be in the accessibility tree *before* its content
changes or the change is not observed as an update — the rule
`LiveTranscriptAnnouncer.tsx:41-45` states in its own doc comment, and which this file violates.
So Pulse's first and most important transition is silent, and an AX probe sees no live region at
all until some *later* transition happens (an absent node exposes no `AXARIALive`). That is
consistent with the measured zero, and it means W40's photographed "1 live region" was the
*blocked* state arriving after mount, not the start.

### F3 — the strip announces its visible copy, not its `announcement` string

`PulseCaptureProgress.tsx:74` puts the carefully flattened sentence on `aria-label`, while the
subtree holds different text (`{state.label}` + `{state.detail}`). Live regions announce from the
changed subtree; `aria-label` supplies the *name* used when you navigate to the node. So the
sentence written for speech is not the one spoken — the truncated 28 px visual copy is
(`.pulse-capture-detail` is `truncate`, `:113`). Two nodes, two vocabularies, one of them dead.

---

## 2. Design

### 2.1 The unit is a capture **state transition**, never transcript content

Re-using W38's measurement rather than re-deriving it (90,423 committed-line inter-arrival samples,
185 live meetings, method in `session8/W38-a11y-interaction.md` §1.1–1.2):

| design | announcements/min p50 | p99 | worst |
|---|---:|---:|---:|
| `aria-live` on the transcript container (the obvious fix) | **95.5** | 139.3 | **145 in one minute** |
| per finished row | 6.4 | 15.6 | 20.4 |
| **capture state transition (this)** | **~0** | — | 2/min after backoff |

The container-level region is not a judgement call — it cannot work. 90.7% of segments are ≤3
words (median **1 word**), `groupIntoSentences` merges a median of **10.8** of them into one
rendered row, and `aria-relevant` defaults to `"additions text"` so every merge announces. At
200 wpm the polite queue needs more speech-seconds than the meeting has elapsed seconds in
**86 of 141 meetings** — and it is the *same* queue a capture failure would have to wait in.

Cross-checked against the two decrypted real meetings named in the brief: 1002 segments / 37.2 min
= **26.9 seg/min** and 459 / 19.8 min = **23.2 seg/min**. Slower than the corpus median, and still
~10× what this design emits for a whole meeting. The choice survives the slow case too.

### 2.2 Which surface, which politeness

| realm | node | politeness | carries |
|---|---|---|---|
| Pulse (`windows/Pulse.tsx`) | **new** `CaptureAnnouncer` — two always-mounted `sr-only` `<output>`s | `polite` + a separate `assertive` node | capture lifecycle transitions |
| Pulse | existing `PulseCaptureProgress` strip | **`aria-live="off"`** | the same truth, *queryable* — kept navigable via `aria-label`, no longer pushed |
| Main window (`LiveTranscript.tsx`) | existing `LiveTranscriptAnnouncer` | `polite` | transcript milestones — **unchanged** |

Two `<output>` nodes rather than one whose `aria-live` flips: React does not guarantee that an
attribute update commits before a text update in the same commit, so a polite→assertive swap can
race its own content. Two fixed-politeness nodes cannot.

**Why the strip stops being a live region.** Two live regions in one realm carrying the same fact
double every announcement. The strip is the weaker of the two — it can only announce transitions
that happen *after* it mounts (never the first), and it announces the truncated visual copy (F3).
It keeps its `aria-label`, so navigating to it still answers "what is capture doing right now?".
Net effect on the AX tree: from **0 regions while idle / 1 while recording** to **2 always
mounted**, and the transition that was previously unannounceable is now the first thing spoken.

**Why Pulse and not the main window.** `start()` invokes `open_pulse_window`
(`useRecording.ts:743`), which calls `w.show()` (`ipc/recording.rs:669`), and *aborts the whole
recording* if it fails (`useRecording.ts:748-757`). So Pulse is guaranteed on screen at the moment
the first announcement fires. Duplicating capture vocabulary into the main window would put one
fact in two JS realms with no shared clock — the hazard the brief names — and would double every
utterance, because nothing hides the main window during a recording. Residual hole stated in §5.

### 2.3 The throttling rule — this is the part that keeps it usable

Three rules, in `lib/captureAnnouncer.ts`:

1. **Edge-triggered on the announced kind, not level-triggered.** Emit only when `kind` differs
   from the kind last *announced*. `captureProgressState` is recomputed ~1 Hz (Pulse quantises
   `elapsedMs` to whole seconds, `Pulse.tsx:617`); a level-triggered region would re-announce every
   second forever. Edge-triggering bounds the count by the number of distinct states the machine
   can visit — 7 kinds, and a healthy meeting visits 2.

2. **A 5 s floor between announcements, coalescing to the latest — never queueing.** When a
   transition is suppressed the state is *not* advanced, so the next tick re-checks and emits the
   **then-current** kind. Intermediates are dropped rather than replayed; a queue is the flooding
   failure in miniature. 5 s is chosen against the machine's own thresholds: the shortest gap
   between two legitimate transitions is `listening`(0 s) → `silent`(`CAPTURE_SILENCE_HINT_MS`,
   6 s), so the floor can never suppress a real state change — it only absorbs flapping input.

3. **Backoff after 6 announcements in a session: the floor rises 5 s → 30 s.** Rules 1 and 2 are
   still unbounded if the *input* flaps (`blocked` clearing and re-arming, or
   `entitlement.minutesRemaining` oscillating around 0 in `Pulse.tsx:137`). A monotone backoff is
   self-limiting and never goes silent. Worst case becomes 6 in the first 30 s then 2/min; a
   healthy meeting never reaches it.

**Exemptions, and why each is safe.** The session's first announcement (no prior announcement to
collide with); a transition **into `blocked`** (a capture failure found after the meeting cannot be
undone — worth interrupting for, and it is the one `assertive` case); and the transition to
`inactive`, i.e. recording stopped, which must not be delayed because `closeRecordingChrome()`
hides the Pulse window within moments (`useRecording.ts:186-188`). Rule 3's backoff still applies
to `blocked`, so a flapping refusal cannot bypass the ceiling.

### 2.4 What it says

Base sentence per kind, with a prefix derived from the *previous announced* kind:

| kind | sentence | politeness |
|---|---|---|
| `blocked` | `Live captions are off. <backend reason>` | **assertive** |
| `paused` | `Recording paused. Audio capture is on hold.` | polite |
| `captioning` | `Captions are coming through.` | polite |
| `silent` | `No sound picked up yet.` | polite |
| `waiting` | `Sound is coming through. Captions are still on the way.` | polite |
| `listening` | `Waiting for the first captions.` | polite |
| `inactive` | `Recording stopped.` | polite |

Prefixes: first announcement of a session → `Recording started. `; recovering from `blocked` →
`Live captions resumed. `; recovering from `paused` → `Recording resumed. `.

So the two lines that did not exist before and matter most:

- `Recording started. Waiting for the first captions.` — fills the measured 7.1 s / p90 17.1 s /
  max 98.4 s silence.
- `Recording started. Live captions are off. <reason>` (assertive) — the observed run's correct
  behaviour: audio **is** recording, captions are **not**, one sentence, no contradiction.

Measured cost for a healthy meeting: **3** (started → captioning → stopped). For the observed
failing run: **3** (started+blocked → stopped, plus at most one recovery). Independent of meeting
length and of vendor segmentation rate.

Copy is written for speech, not reused from the strip: the strip's copy is written for a 28 px
truncating row (`h-7`, `.truncate`), which is the wrong register for a spoken sentence.

---

## 3. What shipped

New:

- `apps/desktop/src/lib/captureAnnouncer.ts` — the pure transition function
  `nextCaptureAnnouncement()`. All three throttle rules and the measurement that forces them are
  in the module doc so the next reader does not have to find this handoff.
- `apps/desktop/src/lib/captureAnnouncer.test.ts` — 18 cases.
- `apps/desktop/src/components/CaptureAnnouncer.tsx` — the two always-mounted `sr-only`
  `<output>`s (`polite` + `assertive`), written imperatively with a clear-then-set.
- `apps/desktop/src/components/CaptureAnnouncer.test.tsx` — 12 cases, 3 of them source-level
  wiring invariants.

Changed:

- `apps/desktop/src/windows/Pulse.tsx` — mounts `CaptureAnnouncer` at the top of the `<main>`
  shell, unconditionally, above the HUD. Derived from the **same input list** the visible strip
  uses (`status`, quantised `elapsedMs`, `finalSegments.length`, `heardAudio`,
  `transcriptPlanNotice`) rather than passed across from it, so the spoken and the drawn state
  cannot drift.
- `apps/desktop/src/components/PulseCaptureProgress.tsx` — `aria-live="off"`. It keeps its
  `aria-label`, so it remains the queryable answer to "what is capture doing right now?".
- `apps/desktop/src/components/PulseCaptureProgress.test.tsx` — the two tests that asserted the
  strip's `polite`/`assertive` values now assert the new contract.

`LiveTranscript.tsx` / `LiveTranscriptAnnouncer` are **unchanged**. They own the transcript
milestone vocabulary, which does not overlap this one.

Layout: the announcer is `sr-only`, i.e. 1 px of out-of-flow box. `collapsedShellContentHeight`
sums the shell's direct children, so the collapsed-compact budget goes 132 → 133 px, still under
the 140 px `PULSE_COLLAPSED_FLOOR_COMPACT_H` floor. No window resize. **Not measured in a running
app — derived from the constants in `Pulse.tsx:33-39` and the budget comment in
`PulseCaptureProgress.tsx`.**

## 4. Verification

```
Test Files  111 passed | 1 skipped (112)
     Tests  1033 passed | 1 skipped (1034)
```

`npx vitest run --project desktop`, run from the repo root. `tsc --noEmit` on
`apps/desktop/tsconfig.json` is clean; `biome check` is clean on all seven touched files.

### The tests fail without the change — proved by mutation, not asserted

Each source file was backed up, mutated to its pre-fix behaviour, re-tested, and restored
(`diff -q` against the backup confirmed byte-identical afterwards each time).

| # | mutation | tests that fail |
|---|---|---|
| A | `CaptureAnnouncer` returns `null` while inactive — i.e. the exact `PulseCaptureProgress` defect | **5** |
| B | drop the edge-trigger guard (level-triggered) | **2** — including "costs three announcements for a healthy meeting" |
| C | drop the 5 s coalescing floor | **1** — "coalesces a flapping input … instead of queueing it" |
| D | restore `aria-live={blocked ? 'assertive' : 'polite'}` on the strip | **2** |
| E1 | mount renamed away in `Pulse.tsx` (substring still present) | **2** |
| E2 | mount deleted from `Pulse.tsx` entirely — the state shipped today | **2** |
| E3 | mount moved below the strip, into an unmountable position | **1** |

E1 is worth recording because **the first version of that test passed under it**: it used
`indexOf('<CaptureAnnouncer')`, which `<CaptureAnnouncerREMOVED` still satisfies. The assertion
is now a boundary-anchored regex (`/<CaptureAnnouncer[\s/>]/`). E3 also passed on the first
attempt, and that one was a bad *mutation* rather than a bad test — the block had been reinserted
immediately before the strip, preserving the ordering; redone properly it fails.

## 5. Verification status — what is proven and what is not

**This was verified in unit tests only. The app was never launched, and unit tests do not close
an a11y criterion here.** What is actually established:

- The regions exist in the DOM before any content lands in them, at the correct politeness, with
  the correct sentences, under a throttle whose bounds are proved arithmetically over 2,232
  simulated 1 Hz ticks (a 37.2-minute meeting).
- The wiring into the Pulse shell survives the five reverts above.

**What would settle it, and nothing less does:** a VoiceOver session on the running app, starting
a real recording, with `axprobe live <pid>` sampled at the same three moments session 8 sampled
(before start, mid-capture, at stop) — the criterion is that the count is **≥2 before capture
starts**, not merely non-zero during it — plus a transcript of what VoiceOver actually speaks at
start, at a refusal, and at stop. Two specific things only that run can decide:

1. Whether WebKit posts `AXLiveRegionChanged` for an `<output>` that was empty at mount and is
   filled later. The pattern is the recommended one and `LiveTranscriptAnnouncer` already relies
   on it, but neither has been observed speaking on this app.
2. Whether `aria-live="off"` on the strip is honoured by VoiceOver, or whether the implicit
   `role="status"` still announces — which would produce the double-speak this design is
   avoiding.

## 6. Residual holes — stated plainly

1. **Minimize Pulse mid-meeting and capture announcements stop reaching you.** `minimizeAndFocusMain`
   (`Pulse.tsx:272`) hides the webview; the React tree stays mounted and the regions keep being
   written, but a screen reader will not speak from a hidden window. The main window announces
   transcript milestones only, and those require transcript evidence — so a refusal that arrives
   after the user minimized Pulse is drawn and not spoken. Fixing it properly needs either a
   Pulse-visibility signal the main window can subscribe to, or an accepted duplicate. Not
   attempted here; it would have widened the diff past the capture surfaces.
2. **`LiveTranscript.tsx:1193` still says "First words appear after ~2 s of speech."** Measured
   against 179 real sessions that is wrong for 65.4% of them and off by 5× at p90. It is
   LUM-0175's item and was deliberately left alone rather than fixed in this diff.
3. **The 1 px shell-height claim in §3 is derived, not measured.** It is below the resize floor by
   7 px on the tight path, so the margin is comfortable, but no running app confirmed it.
4. **Nothing here addresses the contrast half of LUM-0164** (`--lumen-speaker-label-*` at ~3.5:1).
   Separate workstream, untouched.
