# W29 — LUM-0164 accessibility, COLOUR + TICKET half — session 7

**Predecessor:** `session7/W28-a11y.md` (measurement round). W29 applies fixes; it does not
re-audit W28's §4 "verified not broken" list.

**Instrument.** All ratios below come from W28's instrument. Its core
(`parse`/`over`/`lum`/`ratio`/`THEMES`/`backdrops`/`worst`, lines 1-148 of
`scratchpad/w28-contrast.mjs`) was copied **byte-for-byte** (`head -n 148`, md5 verified
identical) into `scratchpad/w29-core.mjs` and imported, so no measurement below rests on a
re-typed constant. W29's own scripts: `w29-focus-ring.mjs`, `w29-focus-ring-accents.mjs`,
`w29-sweep.mjs`, `w29-palette.mjs`.

**Nothing committed.** No git state-changing command was run this round.

---

## Fix 1 — focus ring (W28 P1 / F3). SHIPPED, and it needed to go further than W28 proposed.

`apps/desktop/src/index.css` — four sites, all previously
`color-mix(in srgb, var(--lumen-accent-from) 55%, transparent)`:

| line (post-edit) | rule |
|---|---|
| :337 | `.lumen-interactive-hover / .lumen-tab-pill / .lumen-btn-primary / .lumen-btn-danger:focus-visible` |
| :355 | WCAG 2.4.7 baseline — `a, button, select, input, textarea, [tabindex]:focus-visible` |
| :380-381 | `.lumen-card-interactive:focus-visible` box-shadow ring + border-color |
| :1792 | `.recap-md-editor .recap-md-editor-inner:focus-visible` |

**W28's proposed 80% is not sufficient, and this is a new finding.** W28 measured the ring
against each theme's *default* accent only. `themes.css:829-889` ships **five** user-selectable
accent presets (iris = per-theme default, horizon, ember, meadow, mono) that `ThemeProvider`
writes to `data-accent` on `<html>`. The real matrix is **4 themes x 5 accents = 20 shipped
combinations**.

WCAG 1.4.11 Non-text Contrast, 3:1 floor, worst composited backdrop:

| alpha | worst of 20 | which combination | combinations below 3:1 |
|---|---:|---|---:|
| **0.55 (shipped before)** | **1.99:1** | daybreak/meadow | **16 / 20** |
| 0.70 | 2.42:1 | daybreak/ember | 14 / 20 |
| **0.80 (W28's proposal)** | **2.74:1** | daybreak/ember | **3 / 20** — daybreak/ember 2.74, meadow 2.79, horizon 2.97 |
| 0.90 | 3.08:1 | daybreak/ember | 0 / 20 (margin only 0.08) |
| **1.00 (SHIPPED)** | **3.43:1** | daybreak/ember | **0 / 20** |

Per-theme, default accent — reproduces W28's table exactly, confirming the instrument:

| theme | before (55%) | W28's 80% | **shipped (100%)** |
|---|---:|---:|---:|
| midnight | 2.20 FAIL | 3.06 pass | **3.90 pass** |
| eclipse | 2.38 FAIL | 3.45 pass | **4.53 pass** |
| daybreak | 2.10 FAIL | 3.10 pass | **4.30 pass** |
| aurora | 2.92 FAIL | 4.45 pass | **6.00 pass** |

**Why full opacity rather than 90%.** 90% clears all 20 but by only 0.08 at daybreak/ember, and
the instrument explicitly does not model `backdrop-filter: saturate()` (W28 §1 fidelity caveat) —
a 0.08 margin is not something that can honestly be called verified. Full opacity gives 0.43.
It also **deletes the `color-mix()` expression entirely**, and that expression was the actual
mechanism of the defect: W28 built-CSS-verified that the emitted stylesheet keeps a full-opacity
base rule and an `@supports (color: color-mix(in lab, red, red))` block that overrides it down to
the alpha, so the degraded ring was what shipped in every modern WebView. `outline: 2px solid
var(--lumen-accent-from)` has no fallback divergence.

**Design-doc note (not edited — outside W29's file ownership):** `apps/desktop/DESIGN.md:108`
describes the ring as "accent color-mix". That phrasing is now stale. The governing line in the
same section, "large/UI/meta text ≥ 3:1, in all four themes", is what the change serves.

**Regression gate green:** `npx vitest run --project desktop focusVisible` →
`Tests  3 passed (3)`. `src/focusVisible.test.ts` parses `index.css` structurally and asserts
every bare native control keeps a real (non-`none`) outline; full opacity satisfies it.

Untouched: `index.css:1523` `filter: drop-shadow(... accent-from 55% ...)` — a decorative glow,
not a focus indicator, and not in scope.

---

## Fix 2 — the false WCAG justification (W28 P3). SHIPPED.

`apps/desktop/src/components/SpeakerVoiceTag.tsx:6-22` and
`apps/desktop/src/components/TranscriptSentenceRow.voiceTag.test.tsx:99-108`.

Both claimed the palette sits "near 3.5:1" and that this is "fine/acceptable for the 13 px bold
speaker name". Both halves were false:

- WCAG large text is **18.66 px bold (14 pt)** or **24 px regular (18 pt)**.
  `.lumen-transcript-speaker-name` is 13 px / 700, so it gets **no** exemption — the 4.5:1 body
  floor applied to it all along.
- The palette was not "near 3.5:1". Worst slot measured **2.10:1** (aurora slot 20), with two
  slots below even the 3:1 non-text floor.

Both sites now state the rule correctly and record the real numbers. The *decision* they defend
(keep the 9 px glyph neutral, only ring it with the accent) is unchanged and still correct — but
for the opposite reason: the palette failed AA on the NAME too, so painting the glyph in it would
have compounded a defect rather than stayed inside an allowance.

`npx vitest run --project desktop voiceTag` → `Tests  47 passed (47)`.

**Still uncorrected, outside W29's file ownership:** the same false claim survives in
`docs/project/tickets/desktop-quality/LUM-0134-live-capture-progress-and-speaker-accessibility.md`
lines **236-237** and **281-282** ("measure ≈3.5:1 … tolerable for the 13 px bold name"). That is
a third copy of the reasoning that kept this defect alive. It needs the same correction.

---

## Fix 3 — the speaker palette (W28 F1 / P3). SHIPPED, with one dimension honestly worse.

W28 judged this "its own ticket". I attempted the re-derivation, it cleared the bar, so it
shipped — `apps/desktop/src/themes.css`, the three dark theme blocks (midnight, eclipse, aurora;
byte-identical before the change, verified by md5, and replaced as one unit). Daybreak was
already compliant and is **untouched**.

### Two things W28 did not measure

1. **A second token family.** `--lumen-speaker-line-N` paints the transcript **body text**
   (`transcript.ts` `speakerColor` → `lineStyle`), not just `--lumen-speaker-label-N` (the
   speaker NAME). It is body-size text, so 4.5:1 applies. It was failing too: midnight slot 20
   at 3.94:1, aurora slots 20 (3.67) and 22 (4.26). The real defect was **16 failing tokens, not 12**.
2. **Slots are not assigned in wheel order.** `transcript.ts:349` sets
   `SPEAKER_PALETTE_STRIDE = 11`, so speaker *k* gets slot `(11k mod 30)`. Consecutive speakers
   are therefore never wheel-adjacent. Any separation argument that compares slot *i* to slot
   *i+1* is measuring something the user never sees.

### Before / after, measured from the edited file

| family | theme | before | after |
|---|---|---|---|
| label (speaker NAME) | midnight | **12/30 fail**, worst 2.25:1 | **0/30**, worst 4.96:1 |
| label | eclipse | **9/30 fail**, worst 2.62:1 | **0/30**, worst 5.76:1 |
| label | aurora | **13/30 fail**, worst 2.10:1 | **0/30**, worst 4.62:1 |
| label | daybreak | 0/30, worst 4.73:1 | 0/30, worst 4.73:1 (untouched) |
| line (BODY text) | midnight | **1/30 fail**, worst 3.94:1 | **0/30**, worst 5.59:1 |
| line | eclipse | 0/30, worst 4.58:1 | **0/30**, worst 6.49:1 |
| line | aurora | **2/30 fail**, worst 3.67:1 | **0/30**, worst 5.20:1 |
| line | daybreak | 0/30, worst 4.73:1 | 0/30 (untouched) |

**All 60 dark tokens x 3 dark themes verified ≥ 4.5:1 with W28's unmodified `worst()`.**

### Method, and why the obvious approach was rejected

*Attempt 1* held each slot's OKLCh hue fixed and solved for lightness/chroma. All 30 cleared
4.5:1 — and the palette got **worse**: adjacent separation collapsed from ΔE 0.0290 to 0.0100,
with slots 19 and 20 becoming the same pale lavender. At the lightness the floor forces, the sRGB
gamut has almost no chroma left in the blue/violet arc, so hues 250-300° all converge. This is
exactly the "passes contrast, two speakers look identical" outcome, and it was **not shipped**.

*Shipped:* slots are spaced by equal **arc length** along the curve of most-chromatic colours
that clear the floor, rather than evenly around a hue circle — spending the perceptual budget
where it exists. Rotation chosen to maximise minimum pairwise separation. The `line` family is
regenerated at the same hues and keeps its measured 0.628 chroma ratio to `label`, so it still
reads as the softer companion.

### Separation: the ship/no-ship evidence, in OKLab ΔE

| metric | old | new | |
|---|---:|---:|---|
| **consecutive speakers** (what stride-11 actually puts side by side) — min | 0.1852 | **0.2378** | **+28% better** |
| consecutive speakers — mean | 0.3423 | 0.3411 | unchanged |
| all-30 pairwise — mean | 0.2529 | 0.2525 | unchanged |
| **all-30 pairwise — min (worst pair anywhere)** | 0.0290 | **0.0231** | **21% worse** |

Minimum pairwise ΔE among colours *actually on screen*, by meeting size: new ≥ old at k = 2, 3,
5, 6, 10, 12, 15; new lower at k = 4 (0.1375 vs 0.1607) and k = 8 (0.0714 vs 0.0804), both still
comfortably distinguishable; new lower by 21% only at k ≥ 20.

**The one honest regression.** The worst pair among all 30 is 21% tighter. That dimension is
**mathematically unfixable** at this contrast floor: I computed the ceiling for *any* 30-colour
palette clearing 4.5:1 on aurora's worst backdrop and it is **0.0249** — below today's 0.0290.
Per-theme palettes do not rescue it either (midnight-only 0.0255, eclipse-only 0.0279). So the
choice was never "both"; it was:

- **(A)** 30 readable colours, worst pair 0.023 — reachable only in a 20+ speaker meeting; or
- **(B)** today's 0.029 worst pair, bought with 16 tokens that fail AA, the worst at 2.10:1.

(A) ships. On the metric the gate actually names — adjacent speakers distinguishable — it is 28%
**better**, not preserved-but-worse.

### Regression guard added

`apps/desktop/src/themes.tokens.test.ts` — the existing guard covered **daybreak only**, and that
gap is precisely why the dark palette stayed broken. Added `dark-theme speaker-colour contrast
(WCAG AA)`, an `it.each` over midnight/eclipse/aurora asserting all 60 tokens ≥ 4.5:1 against
`DARK_WORST_BG = [43, 64, 83]` — the fully composited brightest backdrop (aurora, all auras, both
sheens), rounded **up** so the guard is stricter than reality, never more lenient.

Confirmed the guard bites: against it the old colours score label-20 **2.07:1**, label-22 2.71,
label-0 3.50, line-20 3.30 — all rejected.

`npx vitest run --project desktop themes.tokens` → `Tests  8 passed (8)` (was 5).

### Full suite

`npx vitest run --project desktop` → `Test Files  107 passed | 1 skipped (108)`,
**`Tests  966 passed | 1 skipped (967)`**, zero failures. Note: LUM-0164 records a baseline of
"965 passed | 1 skipped". This round adds 3 test cases, so a 965 baseline would predict 968.
The tree carries several uncommitted workstreams, so the ticket's baseline figure is stale rather
than the run being wrong — flagging it rather than quietly restating it.

---

## Fix 4 — in-flight caption + transcript time (W28 F2, F4 / ticket claims 1 and 2). SHIPPED.

W28's finding stands: the ticket's own remedy does not fix the row the text is actually on.
`transcriptRowUi.ts:12,14` puts `transcript-inflight` and `transcript-active` on the **same
element**, so the in-flight caption normally carries the active wash.

**`.transcript-inflight` (non-active row)** — `--lumen-transcript-partial-text` retargeted from
tertiary/muted to `--lumen-text-secondary` in all four theme blocks of `themes.css`:

| | midnight | eclipse | daybreak | aurora |
|---|---:|---:|---:|---:|
| before | 3.27 FAIL | 4.61 pass | 3.00 FAIL | 3.05 FAIL |
| **after** | **5.34 pass** | **7.46 pass** | **4.96 pass** | **4.74 pass** |

**`.transcript-active.transcript-inflight` (the live tail)** — `index.css`, retargeted to
`--lumen-text-primary`:

| | midnight | eclipse | daybreak | aurora |
|---|---:|---:|---:|---:|
| before (partial-text on the wash) | 2.79 FAIL | 3.75 FAIL | 2.77 FAIL | 2.24 FAIL |
| the ticket's proposed fix (secondary) | **4.28 FAIL** | 5.69 pass | **4.30 FAIL** | **3.13 FAIL** |
| **shipped (primary)** | **7.59 pass** | **8.90 pass** | **10.06 pass** | **5.28 pass** |

Provisional-ness is now carried structurally, which the ticket's Risks section already demanded:
the blinking `.transcript-cursor` caret (`index.css:1343`) marks the live tail and the wash marks
"speaking now". Neither costs text contrast.

**`.lumen-transcript-time`** — `--lumen-text-muted` → `--lumen-text-secondary`:
3.27 / 3.51 / 3.00 / 2.90 (**failing all four**) → **5.34 / 7.46 / 4.96 / 4.74**.

Aurora clears by only 0.24 on `--lumen-text-secondary`; that is the margin the whole token rests
on, and it is recorded in the CSS so no one softens it again.

---

## Fix 5 — `.recap-citation-icon` target size (W28 F10). SHIPPED.

`index.css`. 18x18 px buttons with a 1px gap: under the 24px minimum **and** under the spacing
exception (19px centre-to-centre vs the 24px the exception needs). W28 flagged this as the one
target-size failure needing no rendered measurement, since both numbers are stated in the CSS.

WCAG 2.5.8 measures the **target** (the region accepting the pointer), not the visible ink, so
the ink stays 18px — the pill is inline in recap prose and growing it would disturb line rhythm —
and `::after { inset: -3px }` extends the hit area to exactly 24x24. The gap goes 1px → 6px so
the two expanded hit areas sit flush at 24px centre-to-centre without overlapping.

Not addressed (W28 F10's other items, all needing a rendered measurement W29 did not take):
`.lumen-transcript-time` geometry, the per-row clip export button, `.lumen-chapter-tick`.

---

## Fix 6 — the ticket (W28 §0 and F2). SHIPPED.

`docs/project/tickets/desktop-quality/LUM-0164-...md`:

- **Implementation plan corrected.** The retarget-to-secondary remedy is now shown failing on the
  active row (4.28/5.69/4.30/3.13) with what actually shipped in its place. The original text is
  preserved in a `<details>` block rather than deleted — the error is instructive.
- **Defect status marked inline** on all three Problem subsections: 1 and 2 FIXED, 3 STILL OPEN.
- **The ticket's own figures flagged as optimistic** — its instrument omitted the `app-canvas`
  layer, so it ran ~0.1–0.5 light. Same verdicts, softer numbers.
- **W24's mis-scope recorded.** W24 described this ticket as `SessionRecapTab.tsx` +
  `capture_failure.rs` and deferred it as blocked on file ownership. It touches neither file and
  was never blocked. Noted so the deferral is not mistaken for a real dependency.
- Acceptance criteria and Verification updated with measured results and the stale-baseline note.

---

## What is NOT done

- **The live region (WCAG 4.1.3, ticket claim 3).** Untouched — this was the colour half. The
  live transcript still has no `aria-live`/`<output>` anywhere (W28 F5 grepped all seven
  components). Whoever takes it: coarse and polite, state transitions only, never per-row.
- **VoiceOver pass.** Still unpaid, now across LUM-0152, LUM-0164 and this round.
- **The app was never run.** Every number here is computed from source tokens. No live capture,
  no rendered geometry, no observation of the new palette on a real meeting.
- **`prefers-contrast: more`** (`themes.css`) still only swaps glass to opaque and raises no text
  token. Unmeasured, as W28 left it.
- **LUM-0134's two copies of the false 3.5:1 justification** — outside W29's file ownership.
- **`DESIGN.md:108`** still describes the focus ring as "accent color-mix"; stale after this
  change. Also outside ownership.

## Caveats on the evidence

- The instrument does not model `backdrop-filter: saturate()` (W28's own caveat, inherited). It
  rotates chroma rather than luminance for near-neutral backdrops, but the palette work pushed
  saturated colours, so this is a real if second-order unknown. It is why the focus ring went to
  full opacity rather than the 90% that would have cleared 3:1 by only 0.08.
- Adjacent-speaker separation is computed as euclidean distance in OKLab, which is near-uniform
  but not a contrast-sensitivity model, and these are 13px glyphs rather than large patches. The
  *relative* before/after comparison is sound; treat the absolute ΔE figures as ordinal.
- The palette's one genuine regression (worst pair among 30, 0.0290 → 0.0231) is stated rather
  than smoothed over. It is provably unavoidable at this contrast floor — ceiling 0.0249.
