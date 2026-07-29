# W30 — LUM-0164 accessibility, INTERACTION-SEMANTICS half — session 7

**Predecessor:** `session7/W28-a11y.md` (measurement round — F5, F7, F8, F11, patch P4). This round
applies fixes; it does not re-audit W28's §4 "verified not broken" list (focus-visible baseline,
recovery/empty states, motion gating, icon-button naming all left untouched, as instructed).

**Sibling, same ticket, same round:** `session7/W29-a11y-colour-fixes.md` — the colour/CSS/contrast
half (focus-ring alpha, speaker palette, the false WCAG comment). Disjoint file ownership by
design: this round touched only `SpeakerQuickPicker.tsx`, `SpeakerQuickPicker.interaction.test.tsx`,
`VoicesLibrary.tsx`, and the deletion of `ActiveSpeakerIndicator.tsx`/`LiveActiveSpeaker.tsx` +
their tests. **No CSS file, no Rust file, no `lib/transcript.ts`, no `SpeakerVoiceTag.tsx`
touched.**

**Nothing committed.** Every change below is an uncommitted working-tree edit. No git
state-changing command (stash/checkout/reset/commit/clean/add) was run — git was used read-only
throughout (`status`, `diff --stat`, `log`).

---

## Fix 1 — Escape no longer swallowed (W28 F7.1 — WCAG 2.1.2, No Keyboard Trap)

`apps/desktop/src/components/SpeakerQuickPicker.tsx` — the portaled panel's `onKeyDown` (W28's
line 301, now ~line 373 after the other insertions below) was
`onKeyDown={(e) => e.stopPropagation()}`, unconditionally blocking **every** keydown — including
Escape — before it could reach the pre-existing `document`-level listener a few lines above
(`:174-180`) that calls `onClose()`. Because focus is forced into the picker's own input on mount
(`useLayoutEffect`, unchanged), every Escape press originates inside the panel and was killed one
hop before that listener could see it.

**Fix** — the handler now exempts Escape specifically, leaving every other key scoped to the panel
exactly as before (unchanged behaviour for typing, arrow keys, etc. — this was NOT a blanket
"stop calling stopPropagation"):

```
onKeyDown={(e) => {
  if (e.key === 'Escape') return;
  e.stopPropagation();
}}
```

**How verified:** ran the fix in the project's real test runtime — `@vitest-environment happy-dom`,
the identical environment W28 used for its own repro ("demonstrated by a sub-agent in happy-dom").
New test dispatches a genuine `new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })` on
the actual `<input>` element (not on `document` directly, which would not exercise the bug — the
whole defect is about propagation FROM inside the panel) and asserts `onClose` fired exactly once
and `calls` (the mocked dispatch layer) stayed empty. **Directly observed**, not reasoned about —
see the full pass-summary quoted in "Verification run" below. This closes the exact gap W28 named:
"`SpeakerQuickPicker.interaction.test.tsx` has no Escape test."

**What is still unverified:** the mechanism (native DOM bubbling from a portal target up to a
`document`-level listener) is standard browser behaviour and happy-dom models it correctly, but I
did not additionally confirm this in the shipped Tauri WebView — that is the same residual gap W28
already flagged for the ORIGINAL bug, now inherited by the fix. See "Standing verification gap."

---

## Fix 2 — Focus restored to the invoking trigger on close (W28 F7.2 — WCAG 2.4.3, Focus Order)

Added `triggerRef` (`SpeakerQuickPicker.tsx:168-172`), a ref whose initial value is
`document.activeElement` captured during the component's **first render** — i.e. before the
pre-existing `useLayoutEffect` (untouched) moves focus into the picker's own input. A new
`useEffect` with an empty dependency array (`:189-201`) restores focus to that captured element in
its **cleanup**, which fires exactly once, on unmount — the only way this popover ever leaves the
screen (it has no internal open/closed toggle; the parent stops rendering it in response to
`onClose`, exactly as `SpeakerInlineChip.tsx`'s `onClose={() => setAssignOpen(false)}` does today).

Guard, deliberately mirroring the one existing in-repo reference pattern for this exact problem
(`SummaryTemplateManagerModal.tsx:254-259`, read for the pattern, not modified — it is outside file
ownership for this round): skip the restore if the trigger is no longer `.isConnected`, or is
`document.body`/`documentElement`. This is not a hypothetical edge case — W28 F7.2 itself names it:
"correcting five speakers means five full re-traversals ... into a **virtualized** transcript,"
i.e. the exact row whose "···" button opened the popover can be scrolled out and destroyed by the
virtualizer before the correction round-trips. In that case the fix intentionally does **nothing
further** (no fallback target): `SpeakerQuickPicker` is opened from multiple, structurally
different consumers (`SpeakerInlineChip.tsx`, `TranscriptSpeakerAssignMenu.tsx`,
`SessionRecapTab.tsx` — none owned by this round), so there is no single well-known fallback
element to aim for without editing those consumers, and guessing one risked focusing something
wrong in a shape I can't verify from here.

**How verified — three new tests, all directly observed in the real test runtime:**
1. `restores focus to the invoking trigger once the picker unmounts after a successful pick` —
   creates a real `<button>`, focuses it, mounts the picker, picks a target, unmounts (mirroring
   what a real consumer does in response to `onClose`), asserts `document.activeElement ===
   trigger`.
2. `restores focus ... when dismissed via Escape without picking anything` — same, via the Escape
   path from Fix 1, proving the restore is not success-only (the audit's own wording, "every
   correction dumps the user at `<body>`," is about closing in general, not just the happy path).
3. `does not attempt to focus a trigger that has since been removed` — spies on `trigger.focus`,
   detaches the trigger before unmount, asserts the spy was **never called**. This proves the
   `isConnected` guard actually prevents the call (not merely that nothing visibly crashed).

**What is still unverified:** whether a real Tauri WebView's `document.activeElement` behaves
identically to happy-dom for a **mouse** click on the "···" trigger (WebKit on macOS has
historically not always focused a plain button on click, only via Tab/keyboard activation) is a
real-browser question I could not observe here. This does not weaken the WCAG-relevant case: a
keyboard user reaches the trigger via Tab, and Tab-focus is unambiguous in every engine, including
WebKit — the mouse-click case is a bonus, not the requirement.

---

## Fix 3 — Success is now announced (W28 F7.3 — WCAG 4.1.3, Status Messages)

Added `announceSpeakerCorrectionOutcome(message)` plus the exported `SPEAKER_PICKER_ANNOUNCER_ID`
constant (`SpeakerQuickPicker.tsx:111-144`), called once from `finish(true)` (`:264-282`) — the
single funnel every successful path already passed through (cluster reassignment, voice-library
assignment, cluster rename with or without the SC2 merge-confirm, line reassignment, line
new-name, and "Mark unidentified"). Message is a single fixed string, `'Speaker corrected.'`, for
every successful outcome — deliberately not differentiated per action type. This matches the
ticket's own example vocabulary ("Speaker corrected") and P4's explicit "coarse" requirement.

**Why the live region is NOT rendered inside the popover's own JSX:** a successful correction calls
`onClose()` in the same synchronous callback that produces the message, and the real consumer
unmounts `SpeakerQuickPicker` on the very next render. A live region living in that same subtree
would leave the accessibility tree in the same commit as the content change, before any assistive
technology could observe the mutation. Instead the function imperatively creates — once — a
persistent `<output aria-live="polite" aria-atomic="true" class="sr-only">` node appended directly
to `document.body` (the same portal target the popover's own scrim/panel already use) and reuses
it across opens. Text is **cleared then re-set** on every call (two separate writes, not one),
specifically so two corrections in a row that happen to produce the identical string still count
as a real DOM mutation rather than a same-value no-op some assistive tech might not re-announce.

**Why this does NOT reintroduce the P4 flooding risk:** the only call site in the entire file is
inside `finish(true)`, reached exclusively after a network round-trip resolves successfully. It is
never called from render, from the input's `onChange`, or from anything on the live-transcript
path. Verified by reading every call site (there is exactly one) and, behaviourally, by two
negative tests (below) that assert the announcer node does not even exist after a dismiss or a
failure.

**How verified — three new tests, directly observed:**
1. `announces a successful correction to screen readers` — after a successful pick,
   `document.getElementById(SPEAKER_PICKER_ANNOUNCER_ID)` exists, is a real `<output>` element, has
   `aria-live="polite"`, and its `textContent` is exactly `'Speaker corrected.'`.
2. `does NOT announce anything when dismissed without a correction` (Escape) — the announcer node
   does not exist at all.
3. `does NOT announce anything on a failed dispatch` (picker stays open for retry) — same.

**Sanity-checked, not merely assumed:** confirmed `sr-only` was not already used anywhere in this
app (`grep -rn "sr-only" apps/desktop/src` → zero hits before this change — no custom
`corePlugins`/theme override could be silently relied upon), then **built-CSS verified** it
actually compiles, matching W28's own evidentiary standard (used there for the focus-ring finding):
ran `npx vite build` — frontend-only, **output redirected entirely into the scratchpad directory,
never into the project tree** — and grepped the emitted stylesheet:

```
.sr-only{clip-path:inset(50%);white-space:nowrap;border-width:0;width:1px;height:1px;margin:-1px;padding:0;position:absolute;overflow:hidden}
```

Present and correct (Tailwind v4's core visually-hidden utility, unconditionally generated once the
literal class name appears anywhere in scanned source — no custom CSS was added, honouring the
"use `sr-only`, don't touch CSS" constraint for this round).

**What is still unverified:** whether a specific screen reader (VoiceOver in particular) actually
re-announces two identical consecutive strings after a clear-then-set is reasoned from (a) how
`MutationObserver`-visible DOM change generally works — a `.textContent` write always produces a
new text-node childList mutation regardless of string equality to the prior value — and (b) that
this is the same technique established live-region libraries use (e.g. react-aria's announcer).
This is **source-reasoned, not observed**. Real announcement latency/interruption/voice behaviour
is out of reach without VoiceOver — see "Standing verification gap" below.

---

## Decision — the dead `ActiveSpeakerIndicator` / `LiveActiveSpeaker` pair (W28 F5): DELETED

**The finding, independently re-confirmed before acting on it** (not re-audited from scratch, but
the specific consumer-count claim was re-verified precisely, since a deletion decision hinges on
it): a precise grep for JSX usage and import statements (`<ActiveSpeakerIndicator`,
`<LiveActiveSpeaker`, `from '.*ActiveSpeakerIndicator`, `from '.*LiveActiveSpeaker`) across
`apps/desktop/src` found:
- `ActiveSpeakerIndicator` imported/rendered **only** by `LiveActiveSpeaker.tsx:63` and its own
  `ActiveSpeakerIndicator.test.tsx`.
- `LiveActiveSpeaker` (the **component**) rendered **nowhere at all** — not even by its own test
  file, which imports only the pure helper `currentLiveSpeaker`, never `<LiveActiveSpeaker>`.
- A repo-wide grep (`--include="*.ts" --include="*.tsx" --include="*.md" --include="*.json"`)
  found no other consumer, storybook entry, or barrel re-export anywhere. The one other textual
  hit, `PulseCaptureProgress.tsx:38`, is a doc-comment ("same pattern as `ActiveSpeakerIndicator`"),
  confirmed by reading the file — not an import, does not break on deletion.

**Historical context that resolved the "future feature, don't delete" hesitation:** the status
board (`docs/project/status-board.md`, LUM-0034 row) records that this pair **was** wired into a
surface called "EchoTab" during a 2026-07-10 increment ("`ActiveSpeakerIndicator` +
`LiveActiveSpeaker` 'who's speaking now' chip wired into EchoTab"). No file named `EchoTab` exists
in the tree today. The same status-board entry describes two subsequent full-scope redesigns
("Full-window redesign," "Floating-glass system refresh") landing immediately after that line —
consistent with the wiring having been dropped when its host surface was replaced, not with a
feature still awaiting its first integration. This is offered as context, not as the basis of the
decision (the grep-confirmed zero-consumer state stands on its own).

**Why delete rather than wire up:** wiring `LiveActiveSpeaker` into a real surface again requires
adding a render call in whichever page/tab hosts the live transcript today (`LiveTranscript.tsx`,
`SessionDetail.tsx`, `Pulse.tsx`, or similar) — **none of which are in this round's file
ownership**, per the hard constraint that a sibling agent owns everything else and nothing outside
the four named files/component groups may be edited. Reviving it blind also risks re-introducing
exactly the failure mode P4 warns is worse than silence: `LiveActiveSpeaker`'s `aria-live` region
updates on every change of "current speaker" derived from the latest finalized transcript turn,
which in a fast back-and-forth conversation could re-announce many times a minute — a cadence I
have no way to verify is acceptable without the VoiceOver pass neither this round nor the
concurrent W32 pass has performed yet (see below). Shipping an unverified, plausibly-chatty live
region is a worse outcome than the current silence, per the ticket's own instruction.

**Why delete `ActiveSpeakerIndicator.tsx` too, not just the `LiveActiveSpeaker` wrapper:** leaving
`ActiveSpeakerIndicator.tsx` in place after removing its only consumer would trade one confirmed
zero-consumer file for another, still-orphaned one — the least defensible middle state, and the
one likeliest to reappear as a "why is this still here" finding in a future audit. Both are fully
recoverable from git history if `LUM-0034`'s "who's speaking now" chip is ever actually resourced
(nothing here is a destructive git operation — these are ordinary uncommitted working-tree
deletions the owner will see in the diff and can reject).

**Deleted:**
- `apps/desktop/src/components/ActiveSpeakerIndicator.tsx`
- `apps/desktop/src/components/ActiveSpeakerIndicator.test.tsx`
- `apps/desktop/src/components/LiveActiveSpeaker.tsx`
- `apps/desktop/src/components/LiveActiveSpeaker.test.tsx`

**CSS-classname blast-radius check (performed because this round may not touch CSS, only verify
against it):** `.lumen-active-speaker`, `.lumen-avatar-speaking`, `.lumen-speaking-dot` /
`--live` had zero references anywhere outside `ActiveSpeakerIndicator.tsx` and its own test —
deleting the component does not orphan any other component's styling. The CSS rules themselves
were **not touched** (out of file ownership); they simply become unused, which the CSS owner can
address opportunistically.

**Not fixed, flagged for the doc's owner:** `docs/project/status-board.md`'s LUM-0034 row now
describes a wiring that no longer exists in the tree, and this text is stale as of this deletion. I
did not edit it — it is outside this round's file ownership (ticket/status-board files were not on
the owned list) — but it should be reconciled next time that file is touched.

**Net result:** the app is left with **one** working, wired, correctly-scoped live region for the
speaker-identity feature (Fix 3 above), instead of two confirmed-dead ones plus a third
freshly-built one. This directly satisfies the instruction "decide deliberately... do not leave a
third dead variant behind."

---

## Fix 4 — Unlabelled rename field (W28 F8 — WCAG 4.1.2 / 3.3.2)

`apps/desktop/src/pages/VoicesLibrary.tsx:578-584` (Speaker Studio → profile detail → rename) had
no `<label>`, `aria-label`, `aria-labelledby`, or even a `placeholder` — a screen reader announced
only the current value with no indication of the field's purpose, 85 lines below a search box that
at least has a `placeholder` (`"Search speakers..."`, itself a weaker but present accessible-name
source, per HTML-AAM's placeholder-as-fallback rule — which is why W28 flagged the RENAME field
specifically as having "no accessible name at all," not the search box).

**Fix:**
```
aria-label={`Rename ${selected.name}`}
```
Added directly on the `<input>` (`:581`) — the same pattern already used, verbatim, at
`SpeakerInlineChip.tsx:124` (`aria-label={unidentified ? \`Name ${label}\` : \`Rename ${display}\`}`),
so this is consistent with an existing in-repo convention for the identical action, not a new one.
`selected` is guaranteed non-null at this call site (the whole block is already gated behind
`!selected ? ... : (...)`, and sibling lines in the same branch already dereference `selected.name`
/ `selected.id` directly), so no additional null-guard was needed or added.

**How verified:** `tsc --noEmit` clean (confirms `selected.name` type-checks as expected at this
call site); `npx biome check` clean on the file. This is a static, one-line, non-interactive
attribute addition — there is no runtime behaviour to exercise beyond "the attribute is present,"
which is not meaningfully different from reading the source. I did not add a dedicated test file
for this (none existed for `VoicesLibrary.tsx` before this change, and creating a first one was
judged out of proportion to a single-attribute fix); this is a source-reasoned verification, not an
observed one, and is called out as such rather than overclaimed.

**Adjacent observation, explicitly NOT fixed (out of this round's scope):** `VoicesLibrary.tsx`
already has an `actionMessage`/`actionError` mechanism (`:75-76`, rendered `:416-425`) that shows
text like `"Renamed profile to \"X\"."` after a rename — but it is rendered as a plain `<p>` with no
`aria-live` at all, so it is currently silent to a screen reader, the same class of defect as W28
F7.3 but on a different surface. **This was not in W28's F8 finding and is not one of the four
items this round was scoped to fix** ("apply fixes, not re-audit"), so it was left untouched and is
recorded here only so it is not silently lost.

---

## Out of ownership — F11 was NOT fixed, and this is a scope conflict worth flagging

The task brief's "THE WORK" section item 4 names **F11** ("a tabbable control that does nothing
when activated," `RecapTemplatePicker.tsx:352-380`). That file is **not** among the four
file/component groups this round was given edit authority over
(`SpeakerQuickPicker.tsx`, `ActiveSpeakerIndicator`, `LiveActiveSpeaker`, `VoicesLibrary.tsx`, "any
new small component"), and the file-ownership constraint is framed exhaustively ("you own ONLY").
Rather than guess which framing should win, I treated the narrower, safety-justified constraint
(protecting a concurrently-editing sibling agent's files) as authoritative and **did not touch
`RecapTemplatePicker.tsx`**. F11 remains open and should be routed to whichever agent owns that
file — flagging the mismatch explicitly rather than silently dropping the item or silently
overstepping the ownership boundary.

---

## Verification run (quoted, not paraphrased)

Scoped suite, this round's primary changes:
```
✓ src/components/SpeakerQuickPicker.interaction.test.tsx (16 tests) 47ms
Test Files  1 passed (1)
     Tests  16 passed (16)
```
(9 pre-existing dispatch tests, unchanged and still green; 7 new accessibility tests.)

Full frontend suite, run three times across this session (once before the biome fix, once after,
once fresh at the end) — identical, stable result each time:
```
Test Files  107 passed | 1 skipped (108)
     Tests  966 passed | 1 skipped (967)
```
This total reflects the **current shared working tree** (this round's changes together with
`session7/W29-a11y-colour-fixes.md`'s concurrent, disjoint edits landing on the same checkout, not
an isolated copy) — flagging that explicitly rather than presenting a shared number as if it
isolates this round's contribution. This round's own, precisely attributable delta: **+7 tests**
in `SpeakerQuickPicker.interaction.test.tsx` (one existing file, so file count unaffected by the
addition), **−9 tests / −2 files** from deleting `ActiveSpeakerIndicator.test.tsx` (4 cases) and
`LiveActiveSpeaker.test.tsx` (5 cases) — net **−2 tests** contributed by this round in isolation.

Typecheck: `npm run typecheck` (`tsc --noEmit`) → zero output, zero `error TS` matches (checked by
redirecting to a file and grepping, not by trusting a clean-looking tail).

Lint: `npx biome check` scoped explicitly to the three files this round edited (**not** the
repo-wide `npm run lint`, which runs `biome check --write src/` and could have silently reformatted
a sibling-owned file mid-edit — avoided deliberately) → one `useOptionalChain` fixable note,
applied (`trigger && trigger.isConnected` → `trigger?.isConnected`), then re-checked clean:
```
Checked 3 files in 18ms. No fixes applied.
```
Re-ran the scoped test file and the full suite again after that fix — both unchanged (16/16, and
966 passed | 1 skipped).

---

## Standing verification gap (explicit, not papered over)

Nobody has run this app with actual VoiceOver — the same debt LUM-0152 left unpaid and W28 already
flagged as unresolved. This round's fixes are verified in the following senses, and no further:
- **Directly observed, in the project's real test runtime (happy-dom via vitest):** Escape closes
  the picker; focus is restored to the trigger on both the success and Escape-dismiss paths, and is
  correctly skipped for a detached trigger; the success announcement fires with the right element,
  attribute, and text, and does not fire on dismiss or failure.
- **Built-artifact verified:** `sr-only` compiles to real, correct CSS via an actual `vite build`.
- **Source-reasoned, not observed:** that a real screen reader (a) receives the Escape keydown via
  the same native-bubbling path happy-dom models, (b) treats a mouse-click trigger the same way
  happy-dom does (WebKit specifically is the open question), and (c) re-announces two identical
  consecutive live-region messages after a clear-then-set write.

A concurrent pass exists in this same session — `session7/W32-voiceover-pass.md` — using the macOS
accessibility tree (`AXUIElementCopyAttributeValue`, reading `AXARIALive`/`AXFocusedUIElement`
directly) as an evidenced substitute for VoiceOver itself, which its own honesty statement explains
could not safely be enabled unattended on the owner's live workstation. As read at the time of
writing this document, that file's method/isolation sections are complete but its results section
is still an empty placeholder (`<!-- RESULTS BELOW ARE APPENDED INCREMENTALLY AS EACH LEG
COMPLETES -->`, nothing after it) — so it had not yet confirmed or refuted anything about this
round's three fixes specifically. Whoever reads this next should check whether `W32` has since
been completed before treating the "source-reasoned" items above as still open.
