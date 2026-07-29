# W42 — Adversarial sweep of accessibility-contrast claims

Branch `feat/lum-0119-speaker-harness`, HEAD `cb3637d`, all changes uncommitted.
Written incrementally; every number below was **re-derived from source in this
round**, not copied from a prior handoff.

Measurement scripts (scratchpad, not committed):

- `w42-measure.mjs` — token parse + flat-surface enumeration
- `w42-geo.mjs` — samples the real `radial-gradient` geometry from `index.css`
  on a 401x401 grid and reports the brightest/darkest **reachable** point of
  each shipped surface

---

## 0. Conventions (all published, per project method rule)

Every ratio below depends on four choices. Both directions of each are stated.

| # | Convention | Chosen | The other direction |
|---|---|---|---|
| C1 | Luminance formula | WCAG 2.x relative luminance, sRGB | APCA would give different numbers; not used anywhere in this repo |
| C2 | Alpha compositing | source-over onto an opaque backdrop; CSS paints the **first** `background-image` layer on **top**, so paint order is bg-deep → aura-3 → aura-2 → aura-1 | reversing aura order changes results by <0.02:1 here |
| C3 | Aura overlap | **two models, both reported**: (a) *upper bound* — all three auras at full strength on the same pixel (geometrically unreachable: centres are at 15%/0%, 100%/30%, 50%/100%); (b) *reachable* — 401x401 sample of the actual ellipse/stop geometry | (a) is strictly darker-for-light-text / more pessimistic; the prior rounds used (a) |
| C4 | `--lumen-glass-alpha-mult` (transparency slider, 0.35–1.8, default 1.0) | tables use **1.0**; extremes measured and reported where they change a verdict | 1.8 is worst for light text on dark; 0.35 is worst for dark text on daybreak |

**Not modelled**, declared rather than silently dropped:

- `backdrop-filter: saturate(140–190%)` — chroma-only for these near-neutral
  greys; would move luminance by well under 0.5:1 either way.
- `.app-bg::before` / `.pulse-shell-bg::before` noise — 1 px of every 3x3 at
  alpha ≤ 0.02 after `--lumen-noise-opacity`; <0.3% of area luminance.
- 1 px inset hairlines (`--lumen-glass-inset`, `--lumen-glass-rim`) — edge-only,
  never under body text.

### The surfaces that actually carry the text

Traced from source, not assumed:

| Key | Stack | Who renders there |
|---|---|---|
| **P** | `pulse-shell-bg` = bg-deep + 3 auras. **No canvas, no glass.** | Pulse captions. `Pulse.tsx:830` mounts `PulseTranscriptPanel` as a direct child of the `pulse-shell-bg` `<main>` (`Pulse.tsx:523`); `PulseTranscriptPanel.tsx:315` has no glass class; `index.css:560-569` forces `background: transparent !important` on `.pulse-live-captions .transcript-active/.transcript-inflight/.lumen-transcript-turn-text`. `PulseTranscriptPanel.tsx:188` renders `LiveTranscriptCaptionCore`, which calls `speakerColor` (`LiveTranscriptCaptionCore.tsx:110`). |
| **M** | `.app-bg` + `.app-canvas` | Main window body (`Main.tsx:38,42`) |
| **Mg** | M + `.glass` | `LiveTranscript.tsx:1088` — the transcript card when not `fillColumn` |
| **Ms** | M + `.glass-strong` | popovers/pills, **not** the transcript card |

**P is the finding.** It is the only speaker-text surface with no whitening
layer, and it is invariant to `data-glass` (the `off`/`subtle`/`prominent` rungs
only touch canvas/glass tokens, not `pulse-shell-bg`), so no user setting
escapes it.

---

## 1. Task 1 — did the two relayed corrections land, and are they true?

Both landed. `git diff HEAD -- apps/desktop/DESIGN.md
docs/project/tickets/desktop-quality/LUM-0134-*.md` shows the DESIGN.md
§6 rewrite and two `> **CORRECTED 2026-07-29**` blocks in LUM-0134
(around lines 235-245 and 288-298 of the working-tree file).

### 1a. `--lumen-text-muted` — relayed as 3.27 / 3.51 / 3.00 / 2.90:1

**HOLDS.** My independent numbers on the surface that reproduces them
(glass over canvas over all-three-auras, `mult=1`, upper-bound aura model):

| theme | relayed | W42 measured | delta |
|---|---|---|---|
| midnight | 3.27 | **3.30** | +0.03 |
| eclipse | 3.51 | **3.51** | 0.00 |
| daybreak | 3.00 | **3.02** | +0.02 |
| aurora | 2.90 | **2.89** | −0.01 |

Within ±0.03 — consistent with a marginally different sheen treatment. The
*conclusion* is right and in fact **understated**: muted fails 4.5:1 on **every**
enumerated surface in **every** theme, including bare `--lumen-bg-deep` with no
auras at all (midnight 3.74, eclipse 3.66, daybreak 2.98, aurora 3.44). It never
reaches 4.5:1 anywhere.

Full table, `mult=1`, upper-bound aura model (C3a):

| surface | midnight | eclipse | daybreak | aurora |
|---|---|---|---|---|
| A bg-deep only | 3.74 | 3.66 | 2.98 | 3.44 |
| B + strongest single aura | 3.58 | 3.78 | 2.94 | 3.01 |
| C + all 3 auras | 2.86 | 3.77 | 2.76 | 2.37 |
| D canvas over C | 3.66 | 3.82 | 3.00 | 3.23 |
| E glass over D | **3.30** | **3.51** | **3.02** | **2.89** |
| F glass-strong over D | 3.08 | 3.21 | 3.02 | 2.70 |

**Correction to the correction:** DESIGN.md currently says muted "fails even 3:1
in one theme". Under a full surface enumeration that is too generous — muted
drops below 3:1 in **three of four** themes (midnight from surface G on,
daybreak at bare bg-deep = 2.98, aurora from surface B on). Only **eclipse**
stays ≥3:1 at `mult=1` (min 3.14), and even eclipse falls to 2.83 at
`mult=1.8`. The sentence also quotes four numbers without naming the surface or
the multiplier they came from — exactly the convention-dropping this project's
method rules forbid. **Fixed in DESIGN.md (in scope).**

### 1b. Speaker labels — relayed as worst 2.10:1 (aurora slot 20), band 2.10–2.62:1, 13/30 failing

**HOLDS.** My first pass called the band unreproducible; that was my error, and
I am recording it rather than quietly deleting it. The band *is* reproducible
once you find the convention: it is the **per-theme worst on surface E (glass
over canvas over all-three-auras, `mult=1`)** across the three dark themes.
`git show HEAD:apps/desktop/src/themes.css`, pre-repair palette:

| theme (surface E) | labels <4.5:1 | lines <4.5:1 | worst |
|---|---|---|---|
| midnight | 12/30 | 1/30 | 2.29:1 |
| eclipse | 9/30 | 0/30 | 2.62:1 |
| aurora | **13/30** | 2/30 | **2.07:1** |

- **"13 of 30 failing"** — exactly reproduced, and it is the **aurora** count.
- **"aurora slot 20"** — exactly right: the worst token is
  `--lumen-speaker-label-20` = `rgb(101 82 244)`. All three dark themes share one
  identical 60-token palette (verified), so only the backdrop differs.
- **"2.10–2.62:1 band"** — the upper end (2.62, eclipse) matches exactly; the
  lower end is **2.07**, not 2.10. A 0.03 gap, the same systematic offset seen on
  the muted numbers, i.e. a marginally different sheen model — not an error by
  either party.
- LUM-0164:104 states the full per-theme set (12/9/13) and is fully correct.

**The one real defect in the correction** is the method rule this project wrote
down: LUM-0134's CORRECTED block quotes "13 of 30" and the band **without naming
either the surface or the theme**. 13/30 is the aurora figure; midnight is 12/30
and eclipse 9/30. That is "generalised from a subset without naming the subset",
and on a *different* surface the same palette gives wildly different answers —
2.07:1 on E, but 1.05:1 on the (fictional) glass-strong-over-bare-auras stack,
and 3.82:1 over plain `bg-deep`. Replacement text in §6.

### 1c. "13 px bold is not WCAG large text"

**TRUE and independently confirmable without measurement.** WCAG 2.1 defines
large-scale text as ≥18 pt (24 px) regular or ≥14 pt (18.66 px) bold. 13 px bold
is below both, so the floor is 4.5:1 and the 3:1 allowance never applied. The
correction is right.

### 1d. "palette repaired in W29 (aurora now 0/30 failing, worst 4.62:1)"

**Substantively true, number 0.06 optimistic.** Working-tree palette:

- surface E (the convention that reproduces every other W28/W29 figure), aurora:
  **0/60 failing, worst 4.56:1** — not 4.62.
- flat guard constant `rgb(43 64 83)`, all three dark themes: **0/60 failing,
  worst 4.56:1**, and the worst token is `--lumen-speaker-label-21` in every
  case — so the "least-margin slot is label 21" half of `themes.css` is right.
- reachable surfaces (§2): better everywhere except `.glass-strong`.

`themes.css` corrected to 4.56:1 with the backdrop named.

---

## 2. The gap the repair did not close: **daybreak + Pulse captions**

Reachable-geometry model (C3b), `mult=1`, working-tree palette:

| theme | P Pulse | M main | Mg glass card | Ms glass-strong |
|---|---|---|---|---|
| midnight | 6.79 (0/60 fail) | 7.16 (0/60) | 5.63 (0/60) | 4.88 (0/60) |
| eclipse | 8.44 (0/60) | 7.78 (0/60) | 5.96 (0/60) | 4.92 (0/60) |
| **daybreak** | **4.00 (30/60 fail)** | 4.77 (0/60) | 4.88 (0/60) | 4.89 (0/60) |
| aurora | 6.46 (0/60) | 6.63 (0/60) | 5.12 (0/60) | 4.44 (11/60) |

Worst reachable daybreak Pulse backdrop = **rgb(244.0 227.5 239.9)**, Y=0.80731,
at (100%, 35%) — the centre of `--lumen-bg-aura-2` = `rgba(217, 70, 239, 0.1)`
in `.pulse-shell-bg` (`index.css:68`). The daybreak guard in
`themes.tokens.test.ts:124` measures against `--lumen-bg-deep` = rgb(247 245 240),
Y=0.898 — a **brighter** backdrop than any point the Pulse window actually
paints, so the guard is **lenient by construction on that surface**, and 30 of
60 daybreak speaker tokens sit between 4.00:1 and 4.50:1 there.

`Ms`/aurora (11/60 at 4.44:1) is **not** a live defect: no `speakerColor`
consumer renders inside a `.glass-strong` container — `LiveTranscript.tsx:1088`
uses plain `glass`. Recorded so a future move into a stronger surface is known
to be unsafe.

---

## 3. Task 4 — is `themes.tokens.test.ts` a real guard?

**Yes for the ratios; no for its stated scope.**

- It is **not** a token-existence test. `themes.tokens.test.ts:123-205` computes
  real WCAG luminance and contrast and asserts `expect(failures).toEqual([])`.
- **Proof it can go red:** re-running the pre-repair (`git HEAD`) palette against
  the test's own `DARK_WORST_BG = [43, 64, 83]` produces **15/60 failures,
  worst 2.07:1** → `failures` non-empty → the assertion fails. The guard would
  have caught the very regression it was written for.
- It also pins `expect(n).toBe(60)` / `toBeGreaterThan(40)`, so a parser break
  goes red instead of silently passing on zero rows. Good.
- Current state: **8 tests, all passing** (`npx vitest run --project desktop
  themes.tokens`, from the repo root — the `--project desktop` filter does not
  resolve from `apps/desktop/`).

**But two comments in it are false**, and they are exactly the class of claim
this sweep exists to kill:

1. `themes.tokens.test.ts:166-169` — "*rounded UP … so the guard can only ever
   be stricter than reality, never more lenient*". Not true for every shipped
   dark surface: the brightest reachable aurora `.glass-strong` backdrop is
   rgb(45.6 66.5 78.2), Y=0.05074, **above** the constant's Y=0.04805. It is
   conservative for the transcript's real container (`Mg`, aurora Y=0.03735),
   which is the case that matters, but the blanket claim is wrong.
2. `themes.tokens.test.ts:116-122` + `:124` — the daybreak guard is described as
   guarding "the light bg" with no mention that it only covers `--lumen-bg-deep`
   and therefore misses the Pulse surface, where 30/60 tokens fail (§2).

Both corrected in place; no assertion changed, so the suite stays green and no
silent regression is introduced.

---

## 4. Claim register

Verdicts: **TRUE** = reproduced; **FALSE** = contradicted by measurement;
**UNVERIFIABLE** = quotes a number with no stated convention.

| # | File:line | Claim | Verdict | Action |
|---|---|---|---|---|
| 1 | `apps/desktop/DESIGN.md:111-115` | muted "3.27 / 3.51 / 3.00 / 2.90:1 … fails even 3:1 in one theme" | numbers **TRUE** (±0.03); "one theme" **FALSE** — it is two (daybreak on P, aurora on Ms), three under the upper-bound model; no surface named | **FIXED** |
| 2 | `apps/desktop/src/themes.tokens.test.ts:166-169` | dark constant "can only ever be stricter than reality, never more lenient" | **FALSE** as a blanket claim — aurora `.glass-strong` reaches Y=0.05074 > the constant's 0.04805 | **FIXED** |
| 3 | `apps/desktop/src/themes.tokens.test.ts:116-124` | daybreak guard presented as covering the light canvas | **INCOMPLETE** — covers only `bg-deep`; misses Pulse, where 30/60 tokens sit at 4.00–4.50:1 | **FIXED** (gap documented; assertion deliberately unchanged) |
| 4 | `apps/desktop/src/themes.css` midnight muted comment | "0.3a … ~2.5:1 … below the 3:1 UI floor. 0.4 clears it" | numbers **TRUE** (0.3 → 2.48–2.71; 0.4 → 3.25–3.78) but **3:1 is the wrong floor** — muted paints text, so 4.5:1 applies and 0.4 reaches it nowhere | **FIXED** |
| 5 | `apps/desktop/src/themes.css` daybreak tertiary/muted comment | "0.55/0.46 clears ~3:1+ **(UI/large)**" | **FALSE** — same large-text error DESIGN.md was corrected for; 10–12 px meta text gets no exemption. Old alphas reproduce (2.60–2.70 / 1.91–1.95); muted@0.46 is 2.90:1 on Pulse, under 3 as well | **FIXED** |
| 6 | `apps/desktop/src/themes.css` aurora muted comment | "Raised from 0.3 … to clear the 3:1 UI floor" | **FALSE** — 0.4 gives 2.85:1 on `.glass-strong`; and 3:1 was the wrong floor anyway | **FIXED** |
| 7 | `apps/desktop/src/themes.css` aurora palette header | "clears 4.5:1 … with the least margin (label slot 21 = **4.62:1**)" | slot **TRUE** (label-21 is the least-margin slot in all three dark themes); number **0.06 optimistic** — 4.56:1; no backdrop named | **FIXED** |
| 8 | `apps/desktop/src/themes.css` palette header | "Every slot is WCAG AA … against the worst composited backdrop of the three dark themes" | **TRUE for P/M/Mg**, **FALSE for `.glass-strong`** (aurora 4.44:1, 11/60), and silently excludes daybreak-on-Pulse | **FIXED** |
| 9 | `apps/desktop/src/themes.css` partial-text comment | "Secondary measures 4.74-7.46:1 and passes in all four" | **TRUE** (reachable 4.61–9.71) but no surface named; thinnest margin is +0.11 not +0.24 | **FIXED** |
| 10 | `apps/desktop/src/index.css` focus-ring block | "Measured worst-of-20 … 100% -> 3.43:1, **all 20 pass**" | **TRUE for the main window** (my 3.47:1, same convention), **FALSE overall** — Pulse daybreak/ember **2.91:1** fails WCAG 1.4.11 | **FIXED (comment)**; colour fix escalated, see §5 |
| 11 | `apps/desktop/src/index.css` `.lumen-transcript-time` | "muted 3.27 / 3.51 / 3.00 / 2.90:1 … secondary 5.34 / 7.46 / 4.96 / 4.74:1" | **TRUE** (±0.05, surface E) but no surface named | **FIXED** |
| 12 | `apps/desktop/src/components/SessionRecoveryAction.tsx:149-151` | "muted measures **3.8:1** on the dark glass surface (white 0.40 over #07070b + 0.04 white) … secondary **7.2:1**" | **TRUE — exactly.** I measured **3.82:1** and **7.20:1** on the stack it names. My own first-pass verdict of FALSE was wrong; this comment is a model of the practice, because it publishes its convention inline | **NO CHANGE** |
| 13 | `apps/desktop/src/components/PulseCaptureProgress.test.tsx:76-79` | "muted composites to only 2.98:1–3.74:1 … secondary (4.87:1–9.96:1)" | **TRUE — exactly.** Bare `bg-deep`: muted 3.74 / 3.66 / 2.98 / 3.44; secondary 7.32 / 9.96 / 4.87 / 6.87 | **NO CHANGE** (also a do-not-touch file) |
| 14 | `apps/desktop/src/components/SpeakerVoiceTag.tsx:13-19` | "the worst slot measured **2.10:1**" | **2.07:1** under the reproducing convention; no surface named | **REPORT** — outside writable scope, §6 |
| 15 | `apps/desktop/src/components/TranscriptSentenceRow.voiceTag.test.tsx:102-107` | same "2.10:1" figure | same | **REPORT** — outside writable scope, §6 |
| 16 | `docs/…/LUM-0134…md:238-246` and `:294-299` | "worst 2.10:1 … 2.10–2.62:1 band … **13 of 30** slots failing" | worst **2.07:1**; band reproduces as **2.07–2.62:1**; 13/30 is **aurora only** (midnight 12/30, eclipse 9/30) and is quoted without naming theme or surface | **REPORT** — ticket files not editable, §6 |
| 17 | `docs/…/LUM-0134…md:245-246` | "aurora now 0/30 failing, worst **4.62:1**" | 0/30 **TRUE**; worst is **4.56:1** | **REPORT**, §6 |
| 18 | `docs/…/LUM-0134…md` both blocks | "13 px bold is not WCAG large text (18.66 px bold / 24 px regular)" | **TRUE** | none |
| 19 | `docs/…/LUM-0164…md:104` | "12/30 midnight, 9/30 eclipse, 13/30 aurora, worst 2.10:1" | **TRUE** — reproduced exactly on surface E, except worst is 2.07:1. This is the correctly-scoped version of #16 | **REPORT** (minor), §6 |

Files with `N:1` matches that are **not** contrast claims (checked, no action):
`Settings.tsx` (CSS `opacity` values), `scripts/transcription-qa/*.mjs` and
`apps/api/src/rate-limit.test.ts` (rates and DER, not contrast), and the
historical narrative in `docs/project/handoffs/session7/W28-a11y.md` /
`W29-a11y-colour-fixes.md`, which record what *was* measured at the time and are
correct as history.

---

## 5. Live defect found by this sweep (not a documentation problem)

**Focus ring fails WCAG 1.4.11 in the Pulse window on daybreak + `ember`.**

`index.css` sets the ring to `--lumen-accent-from` at full opacity with
`outline-offset: 2px`, so it is measured against the backdrop. Against the
reachable worst backdrop of each surface, all 4 themes × 5 accent presets:

| theme | surface | iris | horizon | ember | meadow | mono |
|---|---|---|---|---|---|---|
| daybreak | **P Pulse** | 3.65 | 3.34 | **2.91** | **3.08** | 8.53 |
| daybreak | M `.app-canvas` | 4.35 | 3.99 | 3.47 | 3.67 | 10.17 |
| daybreak | Mg `.glass` | 4.44 | 4.07 | 3.54 | 3.75 | 10.38 |
| midnight | worst surface (Ms) | 3.84 | 5.35 | 5.06 | 5.96 | 7.75 |
| eclipse | worst surface (Ms) | 3.87 | 5.40 | 5.11 | 6.01 | 7.82 |
| aurora | worst surface (Ms) | 5.77 | 4.87 | 4.61 | 5.42 | 7.05 |

The existing comment's "all 20 pass" is correct **for the main window** — my
worst-of-20 there is 3.47:1 (daybreak/ember), matching their 3.43:1 to within the
usual 0.04. It is wrong for Pulse, because the convention it names
("bg-deep + auras + canvas-fill + sheens") describes a stack the Pulse window
does not have. Pulse buttons do take this ring (`lumen-interactive-hover` on
`Pulse.tsx:818`, plus the bare-control baseline at `index.css:349-354`).

**Not fixed here on purpose.** The fix is to darken
`:root[data-theme="daybreak"][data-accent="ember"] --lumen-accent-from` (`#ea580c`)
and re-check `meadow` (`#059669`, 3.08:1) — a palette decision across 20 shipped
combinations, which does not belong in a documentation sweep. Needs a ticket.

## 6. Claims I could not edit — exact replacement text

### 6a. `docs/project/tickets/desktop-quality/LUM-0134-live-capture-progress-and-speaker-accessibility.md:240-246`

Current:

> (a) The palette was never "near 3.5:1" — the worst slot measured
> **2.10:1** (aurora slot 20, `--lumen-speaker-label-20`), with a 2.10–2.62:1
> worst-case band and **13 of 30 slots failing**. (b) 13 px bold is **not**
> WCAG large text; large text is 18.66 px bold (14 pt) or 24 px regular
> (18 pt), so the 3:1 allowance never applied and the real floor was 4.5:1.
> The palette itself was repaired in W29 (aurora now 0/30 failing, worst
> 4.62:1).

Replace with:

> (a) The palette was never "near 3.5:1". Measured against the composited
> backdrop a transcript row actually sits on — `bg-deep` + all three auras +
> `canvas-fill` + `glass-fill` + both sheens, `--lumen-glass-alpha-mult` = 1 —
> the worst slot was **2.07:1**: `--lumen-speaker-label-20` = `rgb(101 82 244)`,
> on **aurora**, whose cyan/blue auras make it the binding dark theme. The three
> dark themes share one identical palette, so the per-theme spread is entirely
> backdrop: **aurora 13/30 labels failing (worst 2.07:1), midnight 12/30
> (2.29:1), eclipse 9/30 (2.62:1)** — the "13 of 30" figure is aurora's, not a
> global one. The band 2.07–2.62:1 is that per-theme worst, and it only means
> anything with the surface attached: the same palette measures 3.82:1 over bare
> `--lumen-bg-deep` and 1.05:1 over glass-strong-on-auras. (b) 13 px bold is
> **not** WCAG large text; large text is 18.66 px bold (14 pt) or 24 px regular
> (18 pt), so the 3:1 allowance never applied and the real floor was 4.5:1.
> The palette itself was repaired in W29 (aurora now **0/30** failing, worst
> **4.56:1** at `--lumen-speaker-label-21`, same convention).

### 6b. `docs/project/tickets/desktop-quality/LUM-0134…md:295-299`

Current: *"Worst slot measured **2.10:1** (2.10–2.62:1 band, 13/30 slots
failing)"*.

Replace with: *"Worst slot measured **2.07:1** — `--lumen-speaker-label-20` on
**aurora**, over the composited row backdrop (bg-deep + 3 auras + canvas-fill +
glass-fill + sheens, mult=1). Per-theme: aurora **13/30** labels failing,
midnight 12/30, eclipse 9/30; the 2.07–2.62:1 band is that per-theme worst, not
a spread within one theme."*

### 6c. `docs/project/tickets/desktop-quality/LUM-0164…md:104` and `:195`

Line 104 (`12/30 midnight, 9/30 eclipse, 13/30 aurora, worst 2.10:1`) is the
**correctly scoped** version and reproduces exactly. Only change `2.10:1` →
`2.07:1` and append the surface: *"…, worst **2.07:1** against the composited
row backdrop (bg-deep + 3 auras + canvas-fill + glass-fill + sheens, mult=1)"*.
Line 195 carries the same `2.10:1`; same one-token change.

### 6d. `apps/desktop/src/components/SpeakerVoiceTag.tsx:15-16`

Current: *"the worst slot measured **2.10:1**, below even the 3:1 non-text
floor."*

Replace with: *"the worst slot measured **2.07:1** (`--lumen-speaker-label-20`
on aurora, over the composited row backdrop) — below even the 3:1 non-text
floor."*

### 6e. `apps/desktop/src/components/TranscriptSentenceRow.voiceTag.test.tsx:104`

Same one-token change: `2.10:1` → `2.07:1`, with the same parenthetical.

None of 6a–6e changes any conclusion. They are precision and scope fixes; the
underlying corrections were sound.

---

## 7. Verification

- `npx vitest run --project desktop focusVisible tokenReferences themes.tokens`
  → **Test Files 3 passed (3), Tests 14 passed (14)**. (The `--project desktop`
  filter only resolves from the repo root, not from `apps/desktop/`.)
- `npx biome check` on the three edited source files → **Checked 3 files, no
  fixes applied**.
- All edits to `themes.css` / `index.css` are **comment-only**; every
  declaration is byte-identical, which the palette-parsing guard corroborates
  (it still parses exactly 60 tokens per dark theme and passes).
- No git state-changing command was run; `git show HEAD:…` was used read-only to
  obtain the pre-repair palette.
