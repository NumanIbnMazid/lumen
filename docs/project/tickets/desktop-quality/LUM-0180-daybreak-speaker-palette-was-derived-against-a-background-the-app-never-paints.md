# LUM-0180 — The daybreak speaker palette was derived against a background the app never paints

**Status:** Todo
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #238
**Landed:**
**Related:** LUM-0164 (live-transcript accessibility), LUM-0134 (corrected contrast record),
`docs/project/handoffs/session10/W46-pulse-focus-ring.md` (measurement),
`docs/project/handoffs/session9/W42-contrast-claims-sweep.md` (first sighting)

## Problem

30 of the 60 `daybreak` speaker-colour tokens fail WCAG AA on the background the product actually
paints. They measure **4.00:1 – 4.42:1** against a required **4.5:1**. These tokens paint the
speaker NAME (`--lumen-speaker-label-*`) and the transcript BODY TEXT (`--lumen-speaker-line-*`) —
the two things a user reads during a meeting.

The reason this was invisible is more important than the deficit itself. The guard in
`apps/desktop/src/themes.tokens.test.ts` measured every token against the bare constant
`rgb(247 245 240)` (`--lumen-bg-deep`), which is **brighter than any point daybreak actually
paints**. The palette was then tuned until it cleared 4.5:1 against that constant — and the tuning
is legible in the numbers. Against the old constant the tokens cluster at 4.50, 4.51, 4.51, 4.52,
4.53 …; i.e. they were derived to satisfy the guard, with no margin, rather than derived to be
readable. Move to the real backdrop and the same tokens land at 4.00–4.11:1.

The real worst reachable backdrop for speaker text in the Pulse window is
**`rgb(244.0 227.5 239.9)`** — the centre of `--lumen-bg-aura-2` composited over
`--lumen-bg-deep`. `.pulse-shell-bg` carries no `--lumen-canvas-fill` to lift it, and
`.pulse-live-captions` forces the transcript rows transparent (`index.css`), so nothing sits
between the glyph and that aura.

A correction that must not be re-derived: **13 px bold is not WCAG large text.** Large is 18.66 px
bold / 24 px regular. The 3:1 large-text allowance does not apply to speaker labels; their floor is
4.5:1.

Evidence tier: **computed contrast over the shipped tokens**, compositing the real gradient
geometry from `index.css` at a 121×121 sample. No screenshot, no eyeballing. Reproduce by running
the guard described under Verification.

Worst six:

| token | value | measured |
|---|---|---|
| `--lumen-speaker-line-6` | `rgb(94 122 33)` | 4.00:1 |
| `--lumen-speaker-label-9` | `rgb(35 130 27)` | 4.01:1 |
| `--lumen-speaker-label-3` | `rgb(140 108 28)` | 4.01:1 |
| `--lumen-speaker-line-10` | `rgb(29 130 40)` | 4.01:1 |
| `--lumen-speaker-label-8` | `rgb(48 129 16)` | 4.01:1 |
| `--lumen-speaker-label-5` | `rgb(107 119 15)` | 4.01:1 |

Full set (13 labels, 17 lines): labels 3–15; lines 1–17. The failures are contiguous across the
green→cyan arc of the hue wheel, which is the expected signature of a constant-lightness palette:
those hues carry the most luminance at a fixed L, so they are the first to fall.

## Goals

- All 60 daybreak speaker tokens reach 4.5:1 against the reachable worst backdrop, with margin —
  not tuned to land on 4.50.
- Speakers stay visually distinguishable from one another after the re-derivation.
- The AA ratchet in `themes.tokens.test.ts` is deleted, not relaxed.

## Non-goals

- The focus ring. Fixed in W46 via `--lumen-focus-ring`; all 20 theme × accent combinations clear
  3:1 in Pulse (worst 3.61:1).
- The dark-theme speaker guard. It still asserts against the hand-copied constant
  `DARK_WORST_BG = [43, 64, 83]`, which its own comment concedes is lenient for `.glass-strong`
  (11/60 at 4.44:1). Same class of defect, different surface — port it to the `pulseExtremes`
  compositing helper in a follow-up.
- `--lumen-text-muted` / `--lumen-text-tertiary` on daybreak, which also miss 4.5:1 (2.90–3.03:1
  and 3.77–3.99:1). Tracked under LUM-0164.

## Scope

- `apps/desktop/src/themes.css` — the `:root[data-theme="daybreak"]` block,
  `--lumen-speaker-label-0..29` and `--lumen-speaker-line-0..29`.
- `apps/desktop/src/themes.tokens.test.ts` — delete `KNOWN_BELOW_AA`, `RECORDED_WORST`, and the
  ratchet test; the honest AA assertion replaces them.

## Implementation plan

1. Re-derive the daybreak speaker ramp against `rgb(244.0 227.5 239.9)` rather than
   `rgb(247 245 240)`. A constant-lightness hue wheel cannot hold 4.5:1 across all 30 hues on a
   light canvas — the green→cyan arc needs its lightness pulled down. Expect to move from constant
   L to constant *contrast*, varying L per hue.
2. Target ≥ 4.8:1, not 4.5:1. The 0.3 of margin is what stops the next backdrop change from
   silently reintroducing this.
3. Re-check speaker-to-speaker distinguishability after the lightness change — pulling L down on
   one arc compresses the perceptual gaps there. ΔE between adjacent slots is the check.
4. Delete the ratchet.

## Data model / migrations

None. Presentation tokens only.

## Acceptance criteria

- [ ] All 60 daybreak speaker tokens measure ≥ 4.5:1 against `rgb(244.0 227.5 239.9)`; the
      ratchet in `themes.tokens.test.ts` is deleted and the plain AA assertion passes.
- [ ] No two adjacent speaker slots are perceptually indistinguishable after the change.
- [ ] The dark themes are unaffected (their own guard still passes).
- [ ] `npx vitest run --project desktop` is green.

## Verification

- `npx vitest run --project desktop apps/desktop/src/themes.tokens.test.ts` — the honest guard
  composites the surface itself; it does not trust a constant.
- Mutation-check the guard before trusting it green: change one token to a known-bad value and
  confirm the assertion fails with that token named. (Done for the W46 version — reverting
  `--lumen-focus-ring` to `#ea580c` reproduced `daybreak/ember = 2.44:1`.)
- Visual pass on the Pulse window in daybreak with all five accents, transcript expanded.

## Risks / edge cases

- **Distinguishability regression.** Lowering lightness on the green→cyan arc compresses it. The
  palette's job is two things at once — readable and telling speakers apart — and this ticket only
  measures one of them. Do not ship without checking the second.
- **The user transparency slider.** `--lumen-glass-alpha-mult` only ever *lowers* the glass fill,
  and on a light canvas a lower fill means a *darker* backdrop. mult = 1 is therefore not
  automatically the conservative case. The bare-shell surface is the mult = 0 limit and is what the
  guard measures, so this is covered — but any new guard must keep it covered.
- **Do not re-derive the large-text error.** 13 px bold is not large text; the floor is 4.5:1.

## Notes / updates

- 2026-07-29 (W46): filed. The palette deficit was not introduced by this ticket's work — it was
  made *visible* by replacing a guard that measured the wrong background. The old guard reported
  0 failures where the product has 30. Until this lands, `themes.tokens.test.ts` carries a ratchet
  whose test name states the debt, so the number appears in passing CI output rather than being
  hidden by it.
