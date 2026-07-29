# LUM-0134 — Live capture gives no visible progress, and live speakers are distinguished only by colour

**Status:** In Progress  
**Track:** desktop-quality  
**Priority:** P2  
**Owner:** Unassigned  
**Created:** 2026-07-26  
**Updated:** 2026-07-28  
**Issue:** #175
**Related:** LUM-0115, LUM-0118, LUM-0123, LUM-0130,
`docs/project/audits/core-feature-all-vendor-hardening-run-2026-07-26.md`

## Problem

Two end-user problems observed while replaying the registered three-reader
fixture through every implemented live vendor.

**1. No visible sign that transcription is working.** The Pulse transcript panel
defaults to collapsed (`showTranscript` starts `false` in
`apps/desktop/src/windows/Pulse.tsx`). A good "Listening… Captions appear after a
few seconds of speech." placeholder already exists in
`PulseTranscriptPanel.tsx`, but it lives *inside* the collapsed panel, so a user
who has not found the `Captions` toggle sees only a timer, a level bar, and a
vendor name.

This matters because vendors differ sharply in time-to-first-caption.
Speechmatics rendered captions by 00:14, while the ElevenLabs leg sat at 01:04
with nothing visible at all — its realtime protocol commits late. Perceived
reliability therefore depends on which vendor the managed route happens to
select, which the user cannot see or influence. A non-technical user, or an
anxious one recording something important, reasonably concludes the recording is
broken and stops it.

Panel state was also *inconsistent between runs* on the same build: the
Speechmatics leg opened expanded while the Soniox and ElevenLabs legs opened
collapsed. The cause was not established and needs investigation — an
unpredictable default is itself a defect.

**2. Live speakers are distinguished only by colour.** While a session is live,
several turns render as `Unknown speaker` before converging to `Speaker N`, and
during that window the only thing separating two speakers is a coloured dot.
That fails for users with colour-vision deficiency and reads as duplicated rows
to anyone else.

## Goals

- Make "Lumen is hearing you and transcription is running" visible without
  expanding anything, and without implying accuracy.
- Make the wait understandable when a vendor finalizes late, instead of silent.
- Distinguish concurrent unnamed speakers by something other than colour alone.

## Non-goals

- Exposing the vendor name or a latency number as a user-facing quality signal.
- Changing routing, finalization, or speaker-convergence behavior.
- Any accuracy or reliability claim (LUM-0130 owns that boundary).

## User stories

- As someone recording an important meeting, I want to see that transcription is
  running within a few seconds, so I do not stop the recording out of doubt.
- As a user with colour-vision deficiency, I want to tell two unnamed speakers
  apart without relying on the dot colour.

## Scope

### In scope

- A compact always-visible capture-progress state in the collapsed Pulse header.
- Resolving the inconsistent collapsed/expanded default.
- A non-colour differentiator for concurrent unnamed live speakers.

### Out of scope

- Redesigning the Pulse window layout.
- Vendor-specific copy that would leak routing to the user.

## Implementation plan

- `apps/desktop/src/windows/Pulse.tsx` — decide and pin the default panel state;
  surface a compact capture-progress affordance in the collapsed header.
- `apps/desktop/src/windows/PulseTranscriptPanel.tsx` — reuse the existing
  `Listening…` semantics rather than inventing second copy.
- Live speaker rows — add a stable non-colour marker (for example a per-speaker
  index or shape) that survives the `Unknown speaker` phase.

## Data model / migrations

None.

## Acceptance criteria

- [x] With the panel collapsed, a user can tell within a few seconds that
      capture and transcription are running.
- [ ] The panel's default open/closed state is deterministic across runs and
      vendors.
- [x] Two concurrent unnamed live speakers are distinguishable without colour.
- [ ] No copy implies accuracy, verification, or a specific vendor.

## Verification

- [x] Component tests for the collapsed-header progress state and the
      non-colour speaker differentiator.
- [x] Native replays on all three live vendors, including the slow-finalizing
      ElevenLabs lane.
- [x] Contrast and screen-reader pass on the new affordances.

## Risks / edge cases

- A progress indicator must not imply words are being captured accurately; it
  reports capture and stream health only.
- Auto-expanding the panel changes the window height and could surprise users
  who deliberately keep Pulse small.
- Silence is legitimate. The affordance must not read as an error when nobody is
  speaking.

## Notes / updates

- 2026-07-26 — Observed during the LUM-0130 rebuilt-bundle native acceptance
  matrix across Speechmatics, Soniox, and ElevenLabs. A third, cosmetic
  observation from the same runs: one Soniox recap citation rendered a
  zero-width evidence range (`00:13-00:13`).
- 2026-07-26 — **Determinism cause found and fixed.** The Pulse webview is a
  preloaded singleton: `main.rs` builds it hidden at startup and the OS close
  button is intercepted with `prevent_close()` + `hide()`, so the React tree
  survives every stop/start cycle. The `pulse-set-meeting-id` handler reset
  `hasSeenActiveRef` and `muted` but **not** `showTranscript` /
  `showRecordingChrome`, so the disclosure state was scoped to the app launch
  rather than to the recording — and the OS window kept whatever height the last
  `applyPulseSize` set. The observed 380x528 is arithmetically only reachable
  from `COMPACT_WITH_TRANSCRIPT_H = 500` plus the macOS 28 px frame allowance in
  `resize_pulse_window`, i.e. transcript expanded with compact chrome.
  `shouldResetPulseDisclosure` (`src/lib/pulseMeetingIdentity.ts`) now decides
  the reset, and Pulse drives it through the same `resizeThen` path the toggle
  buttons use, so React state and window height return together. Only a
  genuinely different session resets, so re-emitting the same id cannot collapse
  a panel the user just opened. 7/7 unit tests; full JS/TS suite 1,526 passed.
- 2026-07-26 — Honest boundary: no code path can expand the panel without a
  Captions click, so if the three native legs really were cold launches with no
  such click, the trigger lies outside this source tree. The fix makes the
  default deterministic either way; do not close this ticket claiming the
  trigger was proven.
- 2026-07-26 — Two findings for the remaining work. The vendor name is **already
  user-visible** in the collapsed header (uppercase styling is why screenshots
  read "SPEECHMATICS"), which contradicts this ticket's own non-goal and is a
  product decision to surface rather than silently resolve. And the non-colour
  speaker differentiator already exists — `SpeakerAvatar` renders whenever
  `TranscriptSentenceRow` receives `order`, which the two Pulse callers omit —
  but switching it on does not by itself fix the unknown phase, because every
  unmapped row shares the literal label `Unknown speaker`, so initials collapse
  to "US" for all of them. Any marker must key off the diarization speaker id,
  and must not break the `'Unknown speaker'` string comparison that coalesces
  trailing provisional turns.
- 2026-07-26 — Collapsed-header progress affordance still open. It must keep
  total collapsed content at or under 140 px or the window silently grows on
  every recording start; there is roughly 35 px of unused height today. It must
  also not subscribe partials at the shell level — the comment in `Pulse.tsx`
  exists because partials re-render at 3–10 Hz on the audio-capture thread.
- 2026-07-26 — **Collapsed-header progress affordance shipped.** The state
  machine is a pure function, `captureProgressState`
  (`src/lib/captureProgress.ts`), rendered by a memoised leaf,
  `PulseCaptureProgress`, between the HUD and the disclosure strip whenever the
  captions panel is collapsed. States: `paused` → `captioning` (a final landed)
  → `silent` (nothing audible after 6 s) → `waiting` (audio arriving but no
  caption after 20 s, the ElevenLabs lane) → `listening`. Copy reuses the
  expanded panel's `Listening…` / "Captions appear after a few seconds of
  speech." verbatim; a unit test reads `PulseTranscriptPanel.tsx` to keep the two
  surfaces on one vocabulary, and another asserts no state can mention accuracy,
  verification, or a vendor. Both constraints from the note above hold: the strip
  is a fixed 28 px (`h-7`, `overflow-hidden`), so collapsed content is 71 px HUD
  + 28 px + 33 px disclosure = 132 px, inside the 140 px floor; and it takes
  finals only — the `useTranscriptFinals` call Pulse already made now returns its
  length, so no new subscription and no partials at the shell level. `audioLevel`
  is latched once per session in Pulse rather than read per frame (it drops to ~0
  between words), and `elapsedMs` is quantised to seconds so the leaf renders at
  ~1 Hz, not at the 10 Hz heartbeat. The strip is suppressed while a plan notice
  is showing so the two messages cannot contradict each other. Accessibility: an
  `<output aria-live="polite">` carries the sentence (the level bar remains
  `aria-hidden`), the dots are `aria-hidden` decoration reusing
  `.lumen-spinner-dot` and its reduced-motion opt-out, and they hold still while
  paused. 19 new tests; full desktop suite 853 passed / 1 skipped.
- 2026-07-26 — Still open, do not close the ticket: the non-colour differentiator
  for concurrent unnamed live speakers, the native replays on all three vendors,
  and the contrast / screen-reader pass on the new strip. The `Listening…` copy
  is vendor-free, but the vendor label itself is still visible in the collapsed
  header, so the "no copy implies … a specific vendor" criterion stays unticked
  pending that product decision.

- 2026-07-26 — **Accepted behaviour change, recorded deliberately.** Adding the
  strip moves collapsed-compact content from 105 px to 133 px, which crosses the
  `if (h < 120) return;` guard in `Pulse.tsx`. That path previously never called
  `applyPulseSize` at all; it now calls it on mount and whenever the shell height
  changes. Adversarial review verified this cannot grow the window —
  `Math.max(140, 133)` is 140 and `pulse_outer_dimension`
  (`ipc/recording.rs:547`) is a fixed point there under both the macOS 28 px
  frame allowance and the 0.0 branch — and that it is not a per-tick resize,
  since the shell is `h-fit` and the strip is fixed-height, so the
  ResizeObserver only fires on a status transition.
  **The residual delta:** a user who has manually dragged Pulse taller while
  collapsed-compact will now be snapped back to 140 px at recording start, where
  the guard previously left their height alone. Judged acceptable — Pulse is a
  fixed-purpose HUD whose height the app already manages on every disclosure
  toggle — but it is a real change and should be watched for user complaints
  rather than discovered later.
- 2026-07-26 — Measured budget is **133 px** (HUD 71 + strip 28 + disclosure 34),
  not the 132 px first reported; the disclosure strip is 34 px. Verified by
  compiling the app's own CSS with the project's pinned Tailwind and summing
  `offsetHeight` the way `collapsedShellContentHeight` does, at both 320 px and
  380 px widths and with a 400-character detail string.

- 2026-07-26 — **Non-colour speaker differentiator shipped: the voice tag.**
  A small letter chip (`A`, `B`, `C`…) replaces the coloured dot on rows whose
  label carries no identity. Design decisions, in the order they constrain each
  other:
  - **Keyed on the diarization speaker id, never the name.** Confirmed the trap
    from the note above: `speakerInitials('Unknown speaker')` is `US` for every
    unnamed speaker, so switching `SpeakerAvatar` on by passing `order` would
    have drawn the *same* marker on both rows. `voiceTagForSpeaker`
    (`src/lib/voiceTag.ts`) indexes the transcript's own first-appearance order
    instead — a backend numbering order is useless here by construction,
    because an unpromoted speaker is precisely the one missing from it.
  - **Letters, not numbers.** A digit would read as the `Speaker N` numbering
    LUM-0128/0129 reserves for promoted speakers. The speaker NAME is untouched:
    it still renders `Unknown speaker`, and a test asserts it.
  - **Only when the name cannot distinguish.** `isUnknownSpeakerLabel`
    (now the single source of truth for that literal, in `speakerDisplay.ts`)
    gates the marker, so named and `Speaker N` rows keep their existing dot or
    initials avatar and every non-live surface is byte-identical. The
    `LiveTranscriptPartialLayer` coalescing comparison now calls the same
    helper — same behaviour, no second copy of the string to drift.
  - **Append-only tag order.** `mergeVoiceTagOrder` never reorders or drops, so
    an auto-heal that rewrites an early row's speaker cannot swap two people's
    letters mid-meeting. An id not yet in finals (only ever the partial tail)
    takes the next free slot — which is the slot its first final claims, so a
    new voice does not flicker from one letter to another.
  - **Contrast.** The letter is `--lumen-text-primary`, not the speaker accent.
    Only the 1 px ring takes the accent, so colour stays reinforcement.
    > **CORRECTED 2026-07-29 (LUM-0164 / W28).** This bullet originally read
    > *"several `--lumen-speaker-label-*` slots measure ≈3.5:1 on the dark glass
    > surface, tolerable for the 13 px bold name"*. **Both halves were false.**
    > (a) The palette was never "near 3.5:1" — the worst slot measured
    > **2.10:1** (aurora slot 20, `--lumen-speaker-label-20`), with a 2.10–2.62:1
    > worst-case band and **13 of 30 slots failing**. (b) 13 px bold is **not**
    > WCAG large text; large text is 18.66 px bold (14 pt) or 24 px regular
    > (18 pt), so the 3:1 allowance never applied and the real floor was 4.5:1.
    > The palette itself was repaired in W29 (aurora now 0/30 failing, worst
    > 4.62:1). The reasoning above is preserved only so nobody re-derives it.
  - **Screen readers.** The dot it replaces was `aria-hidden`, so two
    consecutive provisional rows were also indistinguishable in audio. The chip
    is `role="img"` with the name `Voice A` — distinguishing without claiming an
    identity.
  - **Row height.** Measured in a harness compiled from the app's own CSS:
    16 px chip inside the meta row's existing 20 px `min-height`, turn height
    75 px before and 75 px after, delta 0 px. Pulse's `sm` rows do not grow.
  Wired into the three live surfaces (`LiveTranscriptCaptionCore` → Pulse and
  `TranscriptOverlay`, plus `LiveTranscript`'s live-caption mode) and their
  partial tails. 30 new tests; full desktop suite 882 passed / 1 skipped;
  `pnpm typecheck` and `pnpm lint` clean.
- 2026-07-26 — Still open after this: native replays on all three live vendors,
  and the contrast / screen-reader pass on the capture-progress strip. The
  vendor label in the collapsed header remains a product decision, so the
  "no copy implies … a specific vendor" criterion stays unticked.

- 2026-07-27 — Voice-tag differentiator shipped, with **two known letter-stability
  defects accepted as follow-ups**. Both preserve within-view distinctness (the
  acceptance criterion), so neither blocked the change, but both are real and
  reproduced, not theoretical:
  - **F1 — letters can swap across a remount.** `useVoiceTagResolver`
    (`hooks/useVoiceTags.ts`) holds tag order in a per-component `useRef`. The
    codebase already solved exactly this in `useStickySpeakerNumbering`, whose
    docstring records why it uses module-level state: "per-component state was
    the original churn bug". Reachable through this ticket's own primary
    interaction — `Pulse.tsx` unmounts the caption core on every Captions
    collapse/expand — so after an auto-heal rewrites a speaker, a fresh mount can
    swap two people's letters.
  - **F2 — the two live surfaces can disagree.** Pulse builds tag order from raw
    grouped finals; `LiveTranscript` builds it from `visibleFinalSentences`,
    which is already coalesced. The same person can be `C` in Pulse and `B` in
    the main window at the same moment.
  Both are fixed by the same change: move tag order to module-level
  meeting-keyed state, mirroring `useStickySpeakerNumbering`.
- 2026-07-27 — Two minor items also found: `LiveTranscriptRowList`
  (`TranscriptSentenceRow.tsx`) has **zero consumers repo-wide**, so the
  `tagOrder` computation added there is dead code; and `hooks/useSpeakers.ts`
  still hardcodes the `'Unknown speaker'` literal rather than using the new
  `isUnknownSpeakerLabel` helper, so the drift risk that helper was introduced to
  remove still exists on that path. Behaviour is correct today.
- 2026-07-27 — Pre-existing contrast issue surfaced but deliberately **not**
  fixed here: several `--lumen-speaker-label-*` slots fail on the dark glass
  surface, which is why the voice-tag letter uses `--lumen-text-primary` and only
  the 1 px ring takes the accent. `SpeakerAvatar` and
  `.lumen-transcript-speaker-name` still carry the underlying problem and warrant
  their own ticket.
  > **CORRECTED 2026-07-29 (LUM-0164 / W28, W29).** This entry originally said the
  > slots measure *"near 3.5:1"* and that this is *"tolerable for 13 px bold
  > text"*. **Both are false.** Worst slot measured **2.10:1** (2.10–2.62:1 band,
  > 13/30 slots failing), and 13 px bold is not WCAG large text (that threshold is
  > 18.66 px bold / 24 px regular), so the applicable floor was 4.5:1, not 3:1.
  > The ticket that followed is **LUM-0164**; the palette was repaired in W29.
- 2026-07-27 — **All four follow-ups closed.** F1 fixed by mirroring
  `useStickySpeakerNumbering`: `useVoiceTagResolver` now holds tag order in
  module-level state keyed by meeting, with a `resetVoiceTagOrderForTests`
  escape hatch, so a Captions collapse/expand keeps the alphabet and a meeting
  switch clears it.
  **Correction to the entry above: the module-level change alone does NOT fix
  F2.** Pulse is a separate Tauri webview (`index.html?pulse`), so it gets its
  own module instance — module state is per JS realm and cannot reach across
  windows. The two surfaces agree only if they fold the *same* list, so
  `LiveTranscript` now passes the raw grouped finals (`baseFinalSentences`)
  instead of the coalesced `visibleFinalSentences`, matching the caption core.
  The coalesced view hides short unresolved runs, so it spent one letter fewer
  and produced the reported `C` vs `B` split. A spent-but-unrendered letter is
  the intended trade — `mergeVoiceTagOrder` is append-only precisely so a
  retired cluster keeps its letter rather than handing it to someone else.
  Residual, not fixed: two windows can still disagree if one of them mounts
  *after* an auto-heal that the other observed live, because neither realm can
  see the other's accumulated order. Closing that needs the order persisted or
  broadcast, which is a bigger change than this defect warrants.
  Minor items: `LiveTranscriptRowList` removed entirely (zero consumers
  repo-wide including tests, so the whole export went rather than just its
  `tagOrder` line — with it the file's only uses of `speakerOrder`,
  `resolveTailViewState`, `tailPrefixCount`, `speakerCaptionName`,
  `speakerColor`, `voiceTagForSpeaker` and the `TranscriptSegment` type);
  `useSpeakers.ts` now uses `UNKNOWN_SPEAKER_LABEL` instead of its own literal.
  Regression cover added in `useVoiceTags.test.tsx` (4 → 12 tests): a remount
  test and two cross-surface tests that fail against the per-component
  implementation, plus a source-level lock asserting neither live surface feeds
  the resolver a coalesced list. Desktop suite 883 → 891 tests, all passing;
  `pnpm typecheck` and `pnpm lint` clean.

- 2026-07-27 — F1 and F2 fixed, plus both minor items. `useVoiceTags` now mirrors
  `useStickySpeakerNumbering`'s module-level meeting-keyed state (with a matching
  test-reset hatch), so letters survive the Captions-toggle remount.
  **F2 needed a second, non-obvious fix:** module-level state does *not* unify
  Pulse with the main window, because Pulse is a separate Tauri webview and
  therefore a separate JS realm — module state is per-realm. The actual cause was
  the two surfaces folding *different lists*: `LiveTranscript` passed the
  coalesced `visibleFinalSentences` while the caption core used raw grouped
  finals, so the coalesced view spent one letter fewer. `LiveTranscript` now
  passes `baseFinalSentences`. Worth noting `useStickySpeakerNumbering`'s own
  docstring claims its order is shared across "EVERY live surface … Pulse" — that
  claim is only true within a single window.
- 2026-07-27 — **Residual, not fixed:** two windows can still disagree if one
  mounts *after* an auto-heal the other observed live, since neither realm sees
  the other's accumulated order. Closing that needs the order persisted or
  broadcast across webviews.
- 2026-07-27 — Regression tests were written to fail against the pre-fix code and
  verified to do so (pre-fix: `a=B, b=A` on remount; `C` vs `B` across surfaces).
  A source-level assertion also pins the `baseFinalSentences` argument, since no
  behavioural hook test can observe that choice. `useVoiceTags.test.tsx` 4 -> 12.
- 2026-07-27 — `LiveTranscriptRowList` removed entirely (zero consumers repo-wide,
  confirmed by search); it was the only consumer of six local imports, so 110
  lines went with it. `useSpeakers.ts` now uses `UNKNOWN_SPEAKER_LABEL`, which
  creates a `useSpeakers` <-> `speakerDisplay` import cycle — safe because the
  constant is only read inside a `useMemo` callback, never at module-eval time,
  and confirmed by a real `vite build` with no circular-dependency warning.

- 2026-07-28 — **Native all-vendor verification complete on the rebuilt app
  bundle.** Every leg used a brand-new isolated data root, the registered
  three-reader LibriSpeech fixture, English, system-audio capture off, and the
  managed local test account. The exact pre-test routing policy was restored
  and read back after the matrix (`version: 60`, Soniox primary/fallback,
  `updatedBy: lum-0088-adverse-native-restore`).
  - Speechmatics: meeting `b98ef9a9-dd0c-4558-ba5c-8203ab8d58cf`,
    74,029 ms, 116 persisted rows, zero rows without a speaker. The accessibility
    tree exposed `Voice A` / `Voice C` while speakers were provisional and the
    collapsed strip announced “Listening. Captions are coming through — open
    Captions to read them.”
  - Soniox: meeting `bf78dd6a-9920-4b49-9883-43099161ea84`, 88,887 ms,
    12 persisted rows, three used speakers, zero rows without a speaker.
    Provisional rows exposed stable `Voice A` / `Voice C` names to assistive
    technology; the saved session header showed three speakers.
  - ElevenLabs: meeting `71803cba-42f6-4a82-b21f-2389409045c5`,
    78,251 ms, eight persisted rows, zero rows without a speaker. The native
    collapsed strip progressed from the early wait to the important slow-lane
    state, “Sound is coming through. Captions are still on the way,” and then
    to “Captions are coming through” when finals landed. A late provisional
    fragment exposed `Voice D`; the saved product header still showed the
    expected three durable speakers.
- 2026-07-28 — **Contrast gate found and fixed one real defect.** The essential
  10 px progress detail used `--lumen-text-muted`, which composites to only
  3.74:1 (midnight), 3.66:1 (eclipse), 2.98:1 (daybreak), and 3.44:1
  (aurora) against the base surfaces. That token only clears a 3:1
  non-text/UI floor; this is normal-sized instructional text and needs 4.5:1.
  A rendered-component regression test was first observed failing, then the
  detail alone moved to `--lumen-text-secondary` (7.32:1, 9.96:1, 4.87:1,
  and 6.87:1 respectively). The focused LUM-0134 suite is 82/82, desktop
  typecheck and `git diff --check` pass, the exact Tauri `.app` bundle rebuilt,
  and a native daybreak replay confirmed the full progress sentence remains
  visible and screen-reader reachable with Captions collapsed.
- 2026-07-28 — **Residual disclosure inconsistency remains open.** Two
  accessibility-driven pointer starts (fresh Speechmatics and Soniox roots)
  surfaced Pulse with Captions expanded, while keyboard `⌘N` starts surfaced it
  collapsed. A later minimized-Pulse pointer-open loop stayed collapsed, so the
  trigger is not deterministic enough to support a safe source fix and may be
  macOS/automation click-through when a newly shown always-on-top window appears
  under the pointer. The source-level meeting-id reset remains correct, but the
  end-to-end determinism criterion is reopened until a red-capable native loop
  distinguishes a real human pointer path from the automation gesture. No
  speculative delay or event suppression was shipped.
