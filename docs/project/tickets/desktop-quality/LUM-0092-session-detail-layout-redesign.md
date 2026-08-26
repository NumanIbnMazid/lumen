# LUM-0092 — Session detail redesign: transcript readability, recap width, AI assistant UX

**Status:** Todo
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-12
**Issue:** #131
**Related:** LUM-0034 (desktop visual refresh), LUM-0019 (UI/UX consistency),
`apps/desktop/src/pages/SessionDetail.tsx`, `apps/desktop/src/components/ConversationAnalyticsPanel.tsx`,
`apps/desktop/src/components/SessionRecapTab.tsx`, `apps/desktop/src/components/SessionAssistant.tsx`

## Owner report (2026-07-12)

> In the Transcript tab, a lot of things are introduced (conversation insights and others) — which is
> great — but the layout needs a redesign: the **main transcript can't be seen**, too many items fall
> into the screen. The transcript should be **clearly visible and highlightable**. In the Recap tab, the
> recap section is **shrunk and padded to the middle** with a lot of free space unused. And the current
> **AI assistant UI/UX is not good/intuitive**. Identify these gaps by running the app live and use the
> proper skills (ui-ux-pro-max, design-review).

## Live QA confirmation (autopilot iter 28, browser mock :1465, `/sessions/mock-1`)

Reproduced all three by running the app. Screenshots taken of Transcript + Recap tabs.

### 1. Transcript tab — the transcript is buried below the fold (primary complaint)
On a 1320×860 viewport, everything ABOVE the actual transcript stacks vertically before a single line
of transcript appears:
1. Session header (title + Rename + Move to Trash)
2. Meta bar (Recorded / Length / Language / Speakers)
3. Tab strip
4. "Click a speaker to assign or name…" hint
5. "1 voice needs a name" + a Speaker chip
6. Speaker-assignment chips row (one chip per speaker)
7. **Conversation insights** — a full per-speaker talk-time bar chart (4 bars with "17s · longest 5s ·
   2 questions" sub-labels), consuming ~⅓ of the viewport height
8. "N lines" counter

→ Only **~2 transcript lines** are visible before scrolling. The transcript — the tab's primary content
— is the least-visible thing on its own tab. The insights + speaker-assignment UI (both valuable) are
eating the transcript's space.

### 2. Recap tab — body inset narrower than the page, wasting horizontal space
The recap controls + recap card are inset ~120px on the left and ~130px on the right, while the header
+ tab strip above them span the full content width. The recap column is visibly narrower than
everything else on the page, so the sides read as empty. (A constrained *reading* width for prose is
good typography, but here it looks unbalanced/wasted rather than intentional.)

### 3. AI Assistant — discoverability / availability unclear
The "AI Assistant" button is present on a completed recording, but activating it does nothing visible
(it appears gated to live sessions — `SessionDetail` closes the assistant when `!isLive`). Combined with
the owner's "not intuitive" note, the assistant's entry point, availability, and panel UX need a rethink.

**Functional bug found + fixed (loopdriver iter 23, bug-hunt on Session Detail).** A concrete cause of the
"not intuitive" feel: `useSessionChat` cleared `sending` **only** on the `chat-response` event, with no
timeout — so if the RPC resolved but the event never arrived (provider error after the RPC returns, dropped
event, app backgrounded), the panel spun **"Thinking…" forever** with the input disabled, no error, and no
retry. Fixed: a 90s client-side fail-safe that un-sticks the panel and shows a retryable error, plus a
reset of chat state on session switch (a prior session's conversation / in-flight "Thinking…" could bleed
into the next). Deterministic fake-timer test (`useSessionChat.timeout.test.tsx`, 3 cases). The remaining
*design* rethink of the assistant entry/availability/panel is still open (this fixed the lock-up, not the
UX).

## Fix direction (design pass — ui-ux-pro-max + /design-review)

Transcript tab (highest priority — transcript must be the hero):
- Make **Conversation insights collapsible/secondary** on the Transcript tab: collapse by default, move
  to a right rail, or relocate to Recap/a dedicated Insights area — so the transcript starts near the top.
- Compress the speaker-assignment affordance (the chips + "needs a name" hint) into a compact bar or a
  popover, not a full stacked block above the transcript.
- Give the transcript its own scroll region that fills the available height. Note: the main transcript
  rows are already selectable (`select-none` is only on the separate floating `TranscriptOverlay`
  window), so "highlightable" here reads as **visual prominence** — make transcript text the clear focal
  point (size/contrast/space), not a selection-enablement bug.

Recap tab:
- Resolve the inconsistent inset — either widen the recap to match the page, center a max-width reading
  column cleanly, or use the free space for a secondary column (decisions/actions/insights rail).

AI Assistant:
- Rethink the entry point + panel UX; clarify availability (live vs. recorded) and make invocation +
  conversation flow intuitive. Evaluate live before redesigning.

## Progress — Slice 1: transcript is now the hero (loopdriver iter 5)

The #1 complaint (transcript buried) is addressed: **Conversation insights is now collapsed by default**
(`ConversationAnalyticsPanel` renders as a native `<details>`; the summary keeps the headline stats
"N speakers · N interruptions" visible; the per-speaker bar chart expands on click). Verified in the
browser mock at 1320px: the transcript went from ~2 visible lines to **~5 visible turns** on load — it
starts right under a one-line insights row instead of below a ~250px chart. Keyboard-accessible (native
disclosure). Desktop suite 516 green; tsc + biome clean.

## Progress — Slice 3: compact the Transcript speaker block (loopdriver iter 7)

Flipped `SpeakerManagementPanel` to its `compact` mode on the Transcript reading surface: the full
instructional hint shrinks to one line and the redundant "N voices need a name" repair block (its
listen-before-naming lives in Speaker Studio) is dropped, keeping just the nameable chips. Verified in
the browser mock: the Transcript tab now shows **~6 turns on load** (vs ~2 originally) — insights
collapse (slice 1) + this compaction together make the transcript clearly the hero. Naming still works
by clicking a chip; the unnamed voice remains visible as its "Speaker N" chip. tsc + biome clean.

## Progress — AI assistant: verified functional; "not intuitive" needs owner specifics (iter 8)

Investigated + exercised the AI Assistant in the browser mock. **Correction:** it is NOT blocked on
completed recordings — the button opens a right-side panel ("AI Assistant · Scoped to this session")
with a welcome message, a session-scope notice, "Try asking" suggestion chips, and a chat input
(`useSessionChat` persists history; `QUICK_QUESTIONS_ENDED` for ended sessions). My earlier "inert
button" read was a missed click, not a bug. So the panel is functional and reasonably designed.

The owner's "not good / not intuitive" is therefore **subjective UX feedback without a concrete
reproducible defect** — guess-redesigning a working feature risks churning the wrong thing. **Awaiting
owner specifics** (logged in `.loopdriver/NEEDS_OWNER.md`): e.g. is it the entry point/discoverability,
the overlay narrowing the transcript, the onboarding verbosity (the session-scope message appears in
both the subtitle and a callout), the live vs. ended behavior, or answer quality? One concrete pain
point unblocks a targeted fix. Minor polish already spotted (redundant scope copy) can ride that pass.

**LUM-0092 AI-actionable scope is otherwise complete** (transcript hero, recap width, speaker
compaction — all verified in the mock).

## Progress — Slice 2: recap width (loopdriver iter 6)

The recap (and notes) reading column was `max-w-3xl` (768px), so on the ~1180px content area it sat
"shrunk and padded to the middle" (~200px gutters), narrower than the full-width header/tabs above it.
Widened both to `max-w-5xl` (1024px). Verified in the browser mock: the recap + its controls row now
span the content width coherently (matching the header), with a small margin so body text isn't
full-bleed. tsc + biome clean.

**Remaining:** compact the Transcript speaker-assignment block; AI-assistant UX.

## Scope
- **In scope:** layout/IA of `SessionDetail` Transcript + Recap tabs; assistant entry-point + panel UX.
- **Out of scope:** the analytics *computation* (ConversationAnalyticsPanel data), recap generation,
  transcription/diarization behavior.

## Acceptance criteria
- [ ] On the Transcript tab, real transcript lines are visible without scrolling (transcript is the
      hero); insights + speaker-assignment are present but secondary/collapsible.
- [ ] Transcript text is selectable + highlightable.
- [ ] Recap tab uses the horizontal space coherently (no unbalanced empty inset).
- [ ] AI Assistant entry point + panel is intuitive; availability is clear.
- [ ] `ui-ux-pro-max` build + `/design-review` pass; Vitest + `tsc` + `biome` green.
- [ ] Before/after screenshots at desktop width; owner sign-off.

## Verification
- [ ] Run the app live (`:1465` mock + a real session), design-review the Transcript/Recap/Assistant
      surfaces, iterate with before/after screenshots.
