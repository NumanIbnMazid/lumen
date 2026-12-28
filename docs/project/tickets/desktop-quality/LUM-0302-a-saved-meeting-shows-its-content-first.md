# LUM-0302 — A saved meeting shows its content first, and speakers are easy to name and fix

**Status:** In Review
**Issue:** #443
**Created:** 2026-09-30
**Updated:** 2026-09-30
**Landed:** commit c4365f61ee89baec6787946dad42dbd994cc7a52 (PR #444), commit 433f2ef718d692311fdcba4dfeccb2c77e813575 (PR #452), commit 2fc7360cd85a7d8144e7684d942e48eb19c9b7bf (PR #453), commit 9cd0393f84bb5053e9b833a7ea8237e9dcf7e826 (PR #454)
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0294, LUM-0299, LUM-0300

## Problem

The owner reported on 2026-09-29 that the speaker UI is not intuitive — live caption labels, fixing a
wrong speaker, the voice library and enrolling, the saved transcript view, and the live transcription
window — and that "some items took long space and cannot show other stuffs for other tabs as well like
audio, transcription".

An audit of the real React frontend in the browser design-QA lane (Vite with the dev-only Tauri
bridge, synthetic data, 960×640 and 1440×900 windows) confirms it:

- **The saved meeting is mostly header.** Above every tab sit a back link, the title with Rename and
  Move to Trash, a folder and tag row, an overview strip (recorded, length, language, speaker
  avatars) and the tab bar; each tab then adds its own toolbar (the recap template bar and a status
  strip; the transcript's speaker chips, "Conversation insights" and a line count). At 960×640 that
  is about 70% of the window: the Recap tab shows no recap text without scrolling, the Transcript
  tab shows two lines, and the Audio tab's synced transcript is below the fold. At 1440×900 it is
  still about half.
- **Transcript lines are noisy.** Each turn spends a row on "Name :", every line shows three icons
  (export clip, edit text, change speaker) at all times, the whole text is tinted in the speaker's
  colour, and a saved transcript opened at the top shows a "Jump to bottom" pill over the text.
- **Naming a speaker is harder than it looks.** An anonymous "Speaker 3" chip gives no hint that it
  can be named; the line picker ("Who spoke this line?") lists the same people under "In this
  meeting" and "Voice library"; "Apply to every line from Speaker 3" is off by default although
  naming an anonymous speaker almost always means all of their lines; and the "Mark unidentified"
  footer is drawn over the last list item.
- **The voice library has no front door for enrolling.** "Speaker Studio" explains recognition well,
  but a voice enters the library only as a side effect of corrections; there is no "add this voice"
  action, the duplicate-merge list dominates each profile, and "Reset all voice data" is the most
  prominent control.

## Goals

- In a saved meeting the content a tab exists for — recap text, transcript lines, audio with its
  transcript — takes most of the window at common sizes.
- Transcript lines read like a conversation: one speaker label per turn, actions on hover or focus,
  readable body text.
- Naming or correcting a speaker is one obvious step, and naming an anonymous speaker covers all of
  their lines unless the reader chooses one line.
- The voice library has an explicit way to add a meeting speaker's voice, and destructive or rare
  actions are not the loudest.

## Scope

### In scope (in this order, each its own reviewed change)

1. **Compact saved-meeting layout** (`apps/desktop/src/pages/SessionDetail.tsx` and its header
   components): one compact header (title with inline rename, meeting facts on one line with the
   folder, tag and an icon-sized Move to Trash), tabs directly under it, and one-row tab toolbars.
2. **Transcript line layout** (`TranscriptSentenceRow.tsx` and the paragraph renderer): speaker and
   time once per turn, actions revealed on hover/focus (still reachable by keyboard), body text in
   the normal text colour with the speaker colour on the label only; no "Jump to bottom" in a saved
   transcript unless the reader has scrolled away from the end they were at.
3. **Speaker correction** (the line picker and speaker chips): "Name…" affordance on anonymous
   speakers, one list without duplicates, "all their lines" as the default for an anonymous source,
   and the footer overlap fixed.
4. **Voice library enrolment** (`VoicesLibrary.tsx`): add a meeting speaker's voice to the library
   explicitly, show how much audio each profile has, and move merge and reset behind deliberate
   actions.

### Out of scope

- Which speaker the engine picks (LUM-0299, LUM-0300) and live caption behaviour (LUM-0294).
- New themes or a visual rebrand; every change uses the existing `--lumen-*` tokens.

## Acceptance criteria

1. At 960×640 the first recap section, at least six transcript lines, and the audio player with the
   start of its transcript are visible without scrolling; at 1440×900 the content area is at least
   70% of the window height.
2. Every changed control stays reachable by keyboard with a visible focus ring, and keeps its
   accessible name.
3. Daybreak and one dark theme checked for every changed state (hover, focus, disabled, empty,
   loading, error), per `.rules/lumen-theming.mdc`.
4. Existing SessionDetail, transcript and picker tests pass; new tests cover the one-row toolbars
   (the insights popover, the speaker chip rail), the default "all their lines" choice for an
   anonymous speaker, and the picker's single list.

## Verification

Browser design-QA screenshots at both sizes in both themes (window content only, synthetic data);
focused vitest suites, the desktop suite, typecheck and lint; a native check in the real window once
it is visible; independent review of each change.

## Notes

2026-09-30 — Opened from the owner's report and the browser design-QA audit (run journal 20:05Z).
Capabilities: no skill loaded yet — the change stays inside the established React and token system
(`apps/desktop/DESIGN.md`, `.rules/lumen-theming.mdc`); an independent reviewer per change.

2026-09-30 — Phase 1 (compact layout) built and checked in the browser design-QA lane (synthetic
data; a synthetic 40-second tone stood in for recorded audio so the real player rendered). Design
choices against the plan: the folder and tag stay visible on the facts line rather than behind an
overflow menu — they fit, and a hidden menu would add a click to a frequent action — and Move to
Trash becomes an icon at the end of that line, keeping its name and confirmation dialog. Measured
(before → after): at 960×640 the Transcript tab shows 6 lines (was 2), the Recap tab shows its first
section (was none), the Audio tab shows the player and 4 lines (was about 1); at 1440×900 the content
below the tab bar is 82% of the window. Keyboard: every changed control is reachable by Tab with a
visible ring (the chip rail's padding keeps rings inside its clip); Insights opens with Enter and
closes with Escape, keeping focus. Daybreak and the default dark theme checked. Found, not changed
here: the recap editor shows an empty paragraph under the recap title (the grouped-layout marker, an
HTML comment, renders as an empty line), and pressing Escape in a chip's rename field leaves focus on
the page body instead of the chip (for phase 3).
2026-09-30 — Phase 2 (transcript lines), stacked on phase 1. What changed: a line's text is in the
normal text colour, with the speaker's colour only on their name and avatar (it used to tint every
word); a line's actions (export a clip, edit the text, change its speaker) moved into a small
toolbar that appears at the right end of the line on hover or keyboard focus, in a 5.5rem margin
kept free so it never covers words, which let the time column shrink from 6.75rem to 3.25rem; on
a touch screen (no hover) the actions keep their place beside the time; and a saved transcript no
longer opens with "Jump to bottom" over its first lines — the pill appears once the reader has been
at the end and scrolled away. Checked in the browser design-QA lane at 960×640 and 1440×900, in
Daybreak and Midnight: hover and Tab both reveal the toolbar, every action shows a focus ring, Tab
runs time → clip → edit → change speaker, the Audio tab's transcript and the Home live captions
read the same way. Considered and left for later: moving the first line's time onto the speaker's
header row (it changes how multi-line paragraphs are built) and the colon after a speaker's name.
Found, not changed: a wrapped line's second row starts 12px left of its first (the text begins
with a separator space; present before this change).
2026-09-30 — Phase 2, after a check in the real macOS window (native lane, background replay build,
a synthetic five-voice meeting): every saved line had a "Correct a part" link under it, nearly
doubling the transcript's height. Every line of that meeting is one slice, so the link offered
nothing the line's own change-speaker button does not. It now appears only on a line built from two
or more slices, where one part may belong to someone else. The browser lane never showed it because
its synthetic transcript carries no slices.
2026-09-30 — Phase 2 after independent review (findings/reviewer-pr452-20260930.md in the run
directory: changes required). Fixed: (1) a line with no actions renders no toolbar and keeps no
margin — the recording window, the overlay, Home captions and the Audio tab had lost 88px of text
width and showed a stray ring on hover; (2) the toolbar is hidden while a line is being edited, so
it no longer covers the text box ("never covers words" was untrue while editing); (3) the **Live**
pill follows a live line's words instead of widening its time column, so words no longer jump 23px
when the line finishes; (4) a live transcript opened from a citation link offers "New captions
below" again. Also: every row of a wrapped line now gets the text's side padding (only the first
row was indented), and with a mouse a narrow window keeps a caption's time beside its text — in the
380px recording window seven captions take 336px instead of 490px (31% less). Not fixed here:
focus falls to the page after the line editor closes (older, noted for the focus-return work).

2026-09-30 — Phase 3 (speaker correction), stacked on phase 1 beside phase 2. The line picker
opened on a numbered speaker nobody has named ("Speaker 3") now starts with "Apply to every line"
ticked — typing a name names them everywhere, and picking an existing person still asks before it
moves all their lines; on a named speaker's line it starts unticked, as before. Each person is
listed once: a voice-library profile named like a speaker already in the meeting is no longer
repeated under "Voice library". "Mark unidentified" no longer covers the last names: the list's
scrolling box was the fieldset itself, which does not clip its overflow (measured before: the last
item's bottom 72px below the footer's top); it is now a div around the fieldset. An unnamed chip
carries a pencil and the accessible name "Name Speaker N". Checked in the browser design-QA lane
at 960×640 in Daybreak and Midnight. The picker's own default stays "one line" (its tests pin it);
the transcript surface sets the new start value, so the chip's cluster picker and other callers
are unchanged. A known browser-lane effect, not a product bug: opening a line picker makes the mock
transcript read "No transcript available" behind it, on this build and on the phase-1 base; the
real app keeps its lines (checked in the native window).
2026-09-30 — Phase 3, after a check in the real macOS window: the only way to keep a typed name in
the speaker picker was the Enter key, and nothing on screen said so. A **Save** button now appears
beside the field once a name is typed; it does exactly what Enter does, including the confirmation
before a name moves every line of the speaker. Checked in the browser design-QA lane in Daybreak and
Midnight: hidden while the field is empty or only spaces, next in the Tab order after the field,
with a visible focus ring.
2026-09-30 — Phase 3 after independent review (findings/reviewer-pr453-20260930.md in the run
directory: changes required). Fixed: (1) "Apply to every line" now starts ticked only when a line's
own speaker button opened the picker — a paragraph header (which promises its own lines) or a slice
of a line ("Correct a part", which fixes one piece) starts unticked; each opener passes its origin;
(2) the picker is keyed by its target, so one opened for another line starts afresh instead of
carrying the previous line's tick, typed name and confirmation; the test that could not fail is
split so each case gets a fresh picker; (3) the runbook no longer says a typed name renames without
asking — it asks once, as picking a person does; (4) the unnamed chip's description no longer
repeats its name, so a screen reader reads "Name Speaker 3" once; (5) the Save button's text uses
the `--lumen-on-accent-text` token; (6) closing a chip's rename field with Escape, Enter, Merge or
Cancel puts focus back on the chip (deferred from phase 1). Left as a suggestion for the owner: when
a typed name is new and the speaker has no name yet, the "every line" confirmation could be skipped,
making naming from a line one step as it is from the chip; kept for now because an earlier review
asked for the confirmation.
2026-09-30 — Phase 3 delta review (approve with nits) follow-up: the picker restores focus to its
opener only when focus went down with it, so re-targeting another line's picker by keyboard keeps
focus in the new picker; the chip sets its return-focus flag only as the field closes, so a click
elsewhere after a name clash is left alone; and a transcript-level test now presses a line's own
button (ticked), its paragraph header and a slice chip (both unticked).
Confirmation round follow-up: Enter in a chip's rename field no longer also presses the chip it
hands focus back to (an emptied field reopened), and the blur a browser fires when a save disables
the field no longer closes it early, so focus returns to the chip after a slow save.

2026-09-30 — Phase 4 (voice library), stacked on phase 1 beside phases 2 and 3. Speaker Studio no
longer opens with "Reset all voice data" as its loudest control: the reset is a named section at
the end of the page with the same confirmation; a profile's Delete is a quiet text control that
opens the same confirmation dialog; and merging waits behind "Same person as another profile? Merge
them" instead of filling every profile. The page subtitle now says how a voice gets in (naming a
speaker in any meeting enrols it — `speaker_rename` creates or updates the profile and enrols the
speaker's stashed prints — so no separate "add a voice" command was needed). Each profile already
shows its speaking time and session count. Checked in the browser design-QA lane at 1440×900 in
Daybreak and Midnight, collapsed and expanded. Left for later: listing, on this page, the voices
from recent meetings that still need a name.
2026-09-30 — Phase 4, after a check in the real macOS window: the empty library's second step said
"Tap an unnamed Speaker N", phone wording that did not say where. It now says to click one in a
meeting's transcript.
Also from the native check: at 960×640, the "How Lumen identifies voices" explanation pushed every
profile below the fold. It is now a one-line toggle once the library has voices, and open while the
library is empty (where it explains what will appear); the first profile moves from below the fold
to about 370px down. The page's action-error text used a fixed rose colour that is too faint on
Daybreak; it now uses the `--lumen-error` token (the same colour on dark themes). Checked in the
browser design-QA lane in Daybreak and Midnight, with the toggle's focus ring.
2026-09-30 — Phase 4 after independent review (findings/reviewer-pr454-20260930.md in the run
directory: approve with nits). Fixed: pressing "Reset all voice data…" no longer drops keyboard
focus onto the page — focus goes to Cancel in the confirmation and back to the button when it
closes (also after a finished wipe); "Delete…" uses the danger hover, so on Daybreak its hover reads
about 6.3:1 instead of 4.08:1; the confirmation's border uses the `--lumen-error` token; the legend's
stale "no hooks" comment is corrected; and the two behaviours with no test now have one each (the
merge question closes when another profile is picked, and is disabled with one profile). Older and
not changed here: the Delete and merge dialogs neither take focus nor close on Escape — worth a
follow-up (a modal dialog with focus trapped).
2026-09-30 — Phase 4 delta review (approve with nits) follow-up: the reset focus returns to the
button only when focus went down with the confirmation, so a failed wipe leaves focus in the error
dialog it opened (tested).

2026-09-30 — All four phases landed on main under the recorded local-verification protocol (`pnpm
ci:parity` passed at the verified head, whose tree the squash commit matches; the owner's written
authorization is quoted on the PR): phase 1 (#444) as commit c4365f61, phase 2 (#452) as commit 433f2ef7,
phase 3 (#453) as commit 2fc7360c, phase 4 (#454) as commit 9cd0393f. In Review: each
criterion was checked phase by phase in the browser design-QA lane and the real macOS window
(Daybreak and Midnight); what remains is the owner's look at the combined result.
