# LUM-0164 — The live transcript's most-read text fails contrast, and nothing is announced

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #205
**Landed:**
**Related:** LUM-0152 (fixed the same class on two other surfaces), LUM-0161 / LUM-0134; `docs/project/handoffs/session6/W19-backchannel-rendering.md` Step 7

## Problem

Three defects on the surface the user looks at most, found while measuring contrast for a
different proposal. **All contrast figures are computed, not eyeballed**, against the real
backdrop stack (`--lumen-bg-deep` → `app-canvas` `--lumen-canvas-fill` → glass card
`--lumen-glass-fill` + `--lumen-glass-sheen`), taking the worse of {plain, brightest aura
point}. The instrument reproduces the two known anchors — `--lumen-text-muted` fails everywhere,
`--lumen-text-secondary` passes everywhere — so it is corroborated rather than asserted.

> **Status of the three defects (W29):** 1 and 2 are **fixed and verified**; 3 is **still open**.
> The figures in 1 and 2 below are this ticket's original instrument, which did not composite the
> `app-canvas` layer and so ran ~0.1–0.5 optimistic. W28's instrument reproduces the same verdicts
> with harsher numbers; the Implementation plan carries the corrected values.

### 1. The in-flight caption fails 4.5:1 in three of four themes — **FIXED (W29)**

`--lumen-transcript-partial-text` resolves to `--lumen-text-tertiary`
(`themes.css:275, 427, 760`) and `--lumen-text-muted` (`themes.css:596`):

| theme | ratio | 4.5:1 |
| --- | ---: | --- |
| (three themes) | **3.40 / 3.02 / 3.66** | **FAIL** |
| eclipse | 5.05 | pass |

**This is the single most-read text on the live surface** — the words arriving while the meeting
is happening, which the user glances at precisely because they cannot give it full attention.

### 2. The seek control's own label fails in all four themes — **FIXED (W29)**

`.lumen-transcript-time` (`index.css:822-833`) uses `--lumen-text-muted` → **3.02–3.74:1, fails
4.5:1 in all four themes.** It is not decoration: it is the label of the control the user clicks
to seek.

### 3. The live transcript has no `aria-live` region at all — **STILL OPEN**

Nothing is announced — not a new row, not a speaker heal, not a correction landing. A screen
reader user gets no signal that the transcript is updating during the meeting.

## Why P2 rather than P1

Nothing is lost or wrong; the text is present and correct, and sighted users in the eclipse
theme are unaffected. But this is the same defect class LUM-0152 already fixed on two other
surfaces after measuring `--lumen-text-muted` at 3.00–3.82:1 in all four themes — so the
remedy is known and cheap, and leaving it means the product is inconsistent about it.

## Goals

- Every body-size string on the live transcript meets 4.5:1 in all four themes.
- Transcript updates are announced.

## Non-goals

- The repo-wide `--lumen-text-muted` sweep. `--lumen-text-muted` is used in 14+ places in
  `index.css` alone; that is its own ticket.
- Any change to speaker attribution (LUM-0161) or to the aside-rendering proposal.

## Implementation plan

> **Corrected 2026-07-29 (W29).** The original plan below the line was wrong on one point and
> incomplete on several others. Read the correction first; the superseded text is kept because
> the error is instructive.

**The retarget-to-secondary remedy does not fix the live tail.** `transcriptRowUi.ts:12,14` puts
`transcript-inflight` and `transcript-active` on the **same element** (asserted by
`transcriptRowUi.test.ts:23-24`, and `index.css` has a dedicated
`.transcript-active.transcript-inflight` rule, so the co-occurrence is designed-for). The
in-flight caption therefore normally sits on the indigo/cyan active wash, which this ticket did
not model. On that wash `--lumen-text-secondary` measures **4.28 / 5.69 / 4.30 / 3.13** — still
failing three of four themes. Shipping the plan as written would have closed the ticket with the
defect intact.

What shipped instead:

- `themes.css` (all four themes) — `--lumen-transcript-partial-text` → `--lumen-text-secondary`.
  Correct, but only for the **non-active** row: 3.27/4.61/3.00/3.05 → **5.34/7.46/4.96/4.74**.
- `index.css` `.transcript-active.transcript-inflight` → **`--lumen-text-primary`**
  (2.79/3.75/2.77/2.24 → **7.59/8.90/10.06/5.28**). This is the only option measured to clear AA
  in all four themes on the row where the text actually lives. "Provisional" is carried
  structurally — the blinking `.transcript-cursor` caret and the wash itself — which is what this
  ticket's own Risks section already required.
- `index.css` `.lumen-transcript-time` → `--lumen-text-secondary` (3.27/3.51/3.00/2.90 →
  5.34/7.46/4.96/4.74). As planned.

Also fixed under this ticket, found while measuring (all detailed in
`docs/project/handoffs/session7/W29-a11y-colour-fixes.md`):

- **Focus ring, WCAG 1.4.11.** `index.css` used
  `color-mix(in srgb, var(--lumen-accent-from) 55%, transparent)` at four sites, measuring
  **1.99–2.92:1** — below the 3:1 non-text floor in **16 of the 20 shipped theme x accent
  combinations**. Now the accent at full opacity: worst of 20 is **3.43:1**. This was the widest
  blast radius of anything in this ticket — it is the focus indicator for every control in the app.
- **Speaker palette, WCAG 1.4.3.** `--lumen-speaker-label-*` (the speaker NAME) failed AA in
  **12/30 midnight, 9/30 eclipse, 13/30 aurora**, worst **2.10:1**; `--lumen-speaker-line-*` (the
  transcript BODY text, which nothing had measured) failed 3 more. All 60 dark tokens re-derived;
  **0/30 fail in every theme**. Guard added to `themes.tokens.test.ts`, which previously covered
  daybreak only — that gap is why this survived.
- **`.recap-citation-icon`, WCAG 2.5.8.** 18x18 px with a 1px gap failed the 24px minimum and the
  spacing exception together. Hit area extended to 24x24 via `::after`; gap widened to 6px so the
  hit areas do not overlap. Visible ink unchanged.

Still open (not colour, not done here): the **live region**. Add a **polite** one to the
transcript container. Biome enforces `useSemanticElements`, so prefer `<output>` over
`role="status"`. Announce coarsely — a per-row announcement on a continuously updating transcript
is unusable, and the live surface's standing constraint is that updates must not steal focus or
attention.

<details><summary>Superseded original plan</summary>

- `themes.css:275, 427, 760, 596` — retarget `--lumen-transcript-partial-text` to
  `--lumen-text-secondary` (measured **5.00–8.54:1**, passes in all four themes). That is the
  substitution LUM-0152 already validated.
- `index.css:822-833` — same substitution for `.lumen-transcript-time`.
- Add a **polite** live region to the transcript container.

</details>

## Data model / migrations

None. CSS variables and one ARIA region.

## Acceptance criteria

- [x] `--lumen-transcript-partial-text` and `.lumen-transcript-time` meet **4.5:1 in all four
      themes**, verified by the computed ratio against the real backdrop stack — **not by eye**.
      Done, **and on the active row as well as the plain row** — the plain-row number alone is
      not sufficient evidence for this criterion.
- [ ] A screen reader announces that the transcript is updating, without announcing every row.
      **Not done** — no live region was added this round.
- [x] No contrast regression on any other transcript token. Every speaker token was re-measured;
      all 60 improved or held.

## Verification

- [x] Contrast recomputed with the same instrument, all four themes, worst-case backdrop.
      Instrument core reused **byte-for-byte** from W28 (md5-verified) rather than re-typed.
- [x] `npx vitest run --project desktop` → **966 passed | 1 skipped**, 107 files passed.
      `npx tsc --noEmit` clean. `npx biome check` clean on all five touched files.
      *Note:* this ticket's stated baseline of "965 passed | 1 skipped" appears stale — W29 adds
      3 cases, which a 965 baseline would put at 968. The tree carries several uncommitted
      workstreams. Flagged rather than silently restated.
- [ ] One VoiceOver pass on a live recording. LUM-0152 left VoiceOver announcement explicitly
      unverified; this ticket is where that debt gets paid. **Still unpaid** — W29 was a colour
      round and did not run the app.

## Risks / edge cases

- `--lumen-text-secondary` is visually stronger than `--lumen-text-tertiary`, so the partial
  caption will read as less obviously provisional. The de-emphasis must be re-expressed
  **structurally** (size, weight, position) rather than by lowering contrast — a
  background-fill chip is **not** viable as a substitute marker: `--lumen-hover-surface` reaches
  only **1.14–1.27:1** against the glass and 3:1 would need an ink alpha of 0.33–0.46, far
  outside any surface token in the system.
- An `aria-live` region on a fast-updating transcript can flood a screen reader. Announce state
  transitions, not content.

## Notes / updates

- 2026-07-29 — Found while measuring contrast for the LUM-0161 aside-rendering proposal, i.e.
  incidentally rather than by looking. Nothing committed; status stays In Progress per LUM-0147.

- 2026-07-29 (W24) — **Scope record correction.** W24 (`session7/W24-open-items.md:293`) recorded
  this ticket as being about `SessionRecapTab.tsx` aria-live regions and capture-failure
  classification in `post_meeting/capture_failure.rs`, and deferred it as **blocked on W20/W21
  file ownership**. Both halves are wrong: this ticket touches neither file, and it is about the
  **live transcript**, not the recap tab. The blocking rationale therefore never applied — the
  work was available the whole time and simply was not started. Recorded here so the deferral is
  not read as a real dependency by whoever picks up the remaining live-region item.

- 2026-07-29 (W28) — Measurement round. No source file edited. Produced the instrument that
  composites the full backdrop stack (including `app-canvas`, which this ticket's original
  instrument missed — hence its slightly optimistic figures) and the finding that this ticket's
  own proposed remedy does not clear AA on the active row.

- 2026-07-29 (W29) — Colour + ticket half **implemented**: focus ring, in-flight caption,
  transcript time, speaker palette (both token families), citation-icon target size, plus a
  regression guard for the dark palette. All verified with the instrument, per theme, before and
  after. **Nothing committed** — the owner has not authorised a commit for this round. Full
  measurements: `docs/project/handoffs/session7/W29-a11y-colour-fixes.md`.
  Remaining on this ticket: the **live region** (WCAG 4.1.3) and the **VoiceOver pass**.

- 2026-07-29 (W29) — **Third copy of the false justification still uncorrected.**
  `LUM-0134-live-capture-progress-and-speaker-accessibility.md:236-237` and `:281-282` repeat the
  claim that the speaker palette measures "≈3.5:1" and that this is "tolerable for the 13 px bold
  name". Both are false (worst slot was 2.10:1; WCAG large text starts at 18.66 px bold, so 13 px
  bold gets no exemption). The two code sites were corrected under this ticket; LUM-0134 was
  outside W29's file ownership and still needs the same fix.
