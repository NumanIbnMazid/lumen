# LUM-0164 — The live transcript's most-read text fails contrast, and nothing is announced

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Landed:**
**Related:** LUM-0152 (fixed the same class on two other surfaces), LUM-0161 / LUM-0134; `docs/project/handoffs/session6/W19-backchannel-rendering.md` Step 7

## Problem

Three defects on the surface the user looks at most, found while measuring contrast for a
different proposal. **All contrast figures are computed, not eyeballed**, against the real
backdrop stack (`--lumen-bg-deep` → `app-canvas` `--lumen-canvas-fill` → glass card
`--lumen-glass-fill` + `--lumen-glass-sheen`), taking the worse of {plain, brightest aura
point}. The instrument reproduces the two known anchors — `--lumen-text-muted` fails everywhere,
`--lumen-text-secondary` passes everywhere — so it is corroborated rather than asserted.

### 1. The in-flight caption fails 4.5:1 in three of four themes

`--lumen-transcript-partial-text` resolves to `--lumen-text-tertiary`
(`themes.css:275, 427, 760`) and `--lumen-text-muted` (`themes.css:596`):

| theme | ratio | 4.5:1 |
| --- | ---: | --- |
| (three themes) | **3.40 / 3.02 / 3.66** | **FAIL** |
| eclipse | 5.05 | pass |

**This is the single most-read text on the live surface** — the words arriving while the meeting
is happening, which the user glances at precisely because they cannot give it full attention.

### 2. The seek control's own label fails in all four themes

`.lumen-transcript-time` (`index.css:822-833`) uses `--lumen-text-muted` → **3.02–3.74:1, fails
4.5:1 in all four themes.** It is not decoration: it is the label of the control the user clicks
to seek.

### 3. The live transcript has no `aria-live` region at all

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

- `themes.css:275, 427, 760, 596` — retarget `--lumen-transcript-partial-text` to
  `--lumen-text-secondary` (measured **5.00–8.54:1**, passes in all four themes). That is the
  substitution LUM-0152 already validated.
- `index.css:822-833` — same substitution for `.lumen-transcript-time`.
- Add a **polite** live region to the transcript container. Biome enforces
  `useSemanticElements`, so prefer `<output>` over `role="status"`. Announce coarsely — a
  per-row announcement on a continuously updating transcript is unusable, and the live surface's
  standing constraint is that updates must not steal focus or attention.

## Data model / migrations

None. CSS variables and one ARIA region.

## Acceptance criteria

- [ ] `--lumen-transcript-partial-text` and `.lumen-transcript-time` meet **4.5:1 in all four
      themes**, verified by the computed ratio against the real backdrop stack — **not by eye**.
- [ ] A screen reader announces that the transcript is updating, without announcing every row.
- [ ] No contrast regression on any other transcript token.

## Verification

- [ ] Contrast recomputed with the same instrument, all four themes, worst-case backdrop.
- [ ] `npx vitest run --project desktop` (baseline **965 passed | 1 skipped**),
      `npx tsc --noEmit` in `apps/desktop`, `npx biome check` on touched files.
- [ ] One VoiceOver pass on a live recording. LUM-0152 left VoiceOver announcement explicitly
      unverified; this ticket is where that debt gets paid.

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
