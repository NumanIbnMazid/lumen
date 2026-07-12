# Desktop app QA — hands-on click-through, 2026-07-12

Ran the desktop frontend (dev browser mock, `:1465`) and exercised every routed
surface + several interaction flows by actually clicking through them, per the
owner directive to run the app and find flaws. This is a UI/interaction pass; the
mock stubs Tauri IPC, so backend-dependent behaviour (real recording, playback,
live diarization) is out of scope here.

## Verified clean

| Surface | Checks | Result |
|---|---|---|
| Home / Live | render, console, render-bug tells | ✅ clean |
| Meetings (SessionsList) | 3 fixtures render; Newest-first order; avatars, status pills (Done/Interrupted), language chips (incl. "Auto · Spanish") | ✅ clean |
| Voices Library | render, console, a11y names | ✅ clean |
| Automations | render, console | ✅ clean |
| Settings — all 7 tabs (General / Cloud & sync / Devices / Transcription / Recap / About / Help) | tab-switch renders each panel | ✅ works |
| Bulk-select → Move to Trash | select 1 → confirm modal | ✅ reads **"Move 1 recording to Trash?"** (singular — verifies the LUM-0019 pluralization fix live) |
| Theme/accent/glass radios | accessible names present (child text) | ✅ (read_page under-reports; DOM accName is correct) |

- **No console errors** on any route.
- **No render-bug tells** (`undefined` / `NaN` / `[object Object]` / `Invalid Date`)
  in visible text anywhere.

## Findings

1. **Search flow was not exercisable in-browser (QA-harness gap — fixed).** Typing in
   the Meetings search box did nothing: the dev mock's `search_meetings` returned the
   full fixture list regardless of query. This is a **mock limitation, not a product
   bug** — the real search is server-side FTS (`search_meetings`, whose escaping +
   bound are already tested, LUM-0042 iters 29/32). Fixed the mock to filter fixtures
   by title-substring + date range so the flow is now demonstrably testable:
   "Acme" → 1 row, "Design" → 1 row, cleared → all 3. (Title-only; a documented
   simplification of the real transcript/summary/speaker match.)

2. **Diagnostics tab shows "Could not load diagnostics" in the mock** — expected (no
   Tauri backend to resolve log paths). The UI **degrades gracefully**: "Open log
   folder" disables, "Copy diagnostic report" + "Open GitHub issue" remain, with a
   clear explanation. Correct behaviour, not a bug.

## Net

The redesigned desktop UI is in **excellent shape** — every surface renders cleanly,
navigation and tab-switching work, the bulk-delete flow is correct end-to-end, and no
console errors or render bugs surfaced. One QA-*harness* gap (search un-exercisable)
was closed so future click-through passes can cover the search UX.

## Session-detail deep-dive (2nd pass)

Exercised `/sessions/:id` and every tab (Recap / Transcript / Notes / Audio /
Video). All render clean — no render bugs, no console errors, not caught in the
error boundary.

- **Transcript** renders the full diarized conversation: named speakers show their
  names (Rashid Khan / Ada Lovelace / Kai), the unnamed voice shows **"Speaker 4"**,
  and turns carry `mm:ss` timestamps. Confirmed **"Speaker 4" is correct-by-design**,
  not a bug: `speakerChipLabel` numbers *unidentified* speakers by
  `stableSpeakerOrder` (first-appearance order), and that voice (`sp-3`) is the 4th
  distinct one to speak. The vendor label "S3" is internal, not the display number.
- **Recap tab was empty in the mock (QA-harness gap — fixed).** `get_summary`
  returned null, so the whole recap surface — the app's core output — couldn't be
  QA'd in-browser. Added a `MOCK_SUMMARY` fixture (SummaryPayload shape: 2 sections
  with content, 2 action items, key timestamps) and served it from `get_summary`.
  The Recap tab now renders fully populated (grouped template layout, section bodies,
  actions, the language/template/length controls, Export + AI Assistant) — verified
  no crash, no render bugs. Dev-only, `import.meta.env.DEV`-gated.

## Speaker Studio (Voices Library) — 3rd pass

The `/voices-library` (Speaker Studio) rendered **empty** in the mock (its
`list_voice_library_profiles` fetch returned `[]`) — so the whole voice-library
surface, central to the speaker-identity value prop, couldn't be QA'd. Added a
`MOCK_VOICE_PROFILES` fixture (3 profiles matching the speaker names, with
session/segment/speaking-time stats). It now renders fully populated and correct:
top stats (Profiles 3, Sessions linked 6, Segments 433, Total speaking 20:40), the
"How Lumen identifies voices" explainer (Recognised/Confirmed/Unidentified), the
searchable profile list with colour-initial avatars + pagination, and the profile
detail (rename/delete, per-profile stats, "Cleanup duplicates" merge picker).
No render bugs, not caught by the error boundary. Dev-only fixture.
(Per-profile *associated sessions / speaker links* still show empty — those come
from a detail fetch the mock doesn't serve; the main list + stats are the QA win.)

## Keyboard focus-visibility pass (2026-07-12, real browser-driver)

Did the keyboard-focus pass the earlier round couldn't (real browser driver now
available). Programmatically focused every visible interactive control on the
session-detail surface and read the computed focus indicator. **Found a real WCAG
2.4.7 (Focus Visible) gap:** the app's focus ring was **opt-in** — only elements
carrying a utility class (`.lumen-interactive-hover`, `.lumen-btn-primary`, …) got the
accent outline. **5 of 30 focusable controls had NO visible keyboard-focus indicator:**
the recap language `<select>`, the recap length `<select>`, the "Recap template"
`<button>`, a nav `<a>`, and the recap rich-text editor region (`.recap-md-editor-inner`,
which explicitly `outline: none`).

**Fixed** (`apps/desktop/src/index.css`): added a WCAG 2.4.7 **baseline** —
`a/button/select/input/textarea/[tabindex]:focus-visible` gets the same accent outline
as the existing utility rings, so no focusable control is ever focus-invisible; the
richer class-based rings still win on specificity. Plus a targeted `:focus-visible` ring
for the recap editor (keyboard-only, so click-to-edit stays ring-free). Re-audited:
**0 of 30 controls now missing a focus ring**; ring renders cleanly on native selects,
no layout shift. Scoped to `:focus-visible` so mouse/touch interactions are unchanged.
desktop suite 511 green, tsc + token-guard clean.

## Meetings-library interaction pass (2026-07-12, iter 16)

Exercised the Meetings library filters/sort/search end-to-end in the real browser. **Clean:**
sort (Name A–Z reorders correctly), search (title substring filters live; "acme" → 1 row), the
distinct empty state ("No sessions match your search — try a different term or widen the date
range" + "Clear search & filters"), and date-range filtering (a future `From` of `31/12/2099`
correctly yields 0 rows, so `dd/mm/yyyy` parsing + range compare work). No console errors.

**Real bug found + fixed — session dates omitted the year across calendar years.**
`formatSessionDate` (`lib/sessionFormat.ts`) always rendered `{month:'short', day:'numeric'}`, so a
meeting from **Oct 9 2025** viewed on **Jul 12 2026** displayed as a bare **"Oct 9"** —
indistinguishable from this year's Oct 9. For a library that accumulates meetings across years this
is genuinely ambiguous. Fixed: include the year only when the session's calendar year differs from
"now" (same-year dates stay compact). Verified live — the fixtures now read "Oct 9, 2025". The
formatter is shared, so the fix lands consistently across **SessionsList, Home, Session detail,
Voices Library, Trash, and notes** (6 surfaces). 2 regression tests added; desktop suite 516 green.

## Follow-ups for later passes

- Notes / Analytics tabs + Speaker Studio per-profile detail still render empty in
  the mock — enrich those fetches next for full coverage.
- ~~A CSS/DOM regression guard for the focus-visible baseline~~ **DONE (iter 12):**
  `src/focusVisible.test.ts` — a structural CSS-rule parse (comment-stripped, so it survives
  reformatting) asserting every bare native control (`a/button/select/input/textarea` +
  `[tabindex]`) keeps a real `:focus-visible` outline. jsdom can't resolve `:focus-visible`
  computed styles, so the structural parse is the pragmatic guard; deleting the WCAG 2.4.7
  baseline now fails CI.
