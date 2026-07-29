# W46 — Pulse focus ring + an honest tokens guard

**Date:** 2026-07-29
**Branch:** `feat/lum-0119-speaker-harness` (nothing merged; no commit SHA to cite)
**Evidence tier:** **computed contrast over shipped tokens.** Every number below comes from
compositing the real gradient geometry in `apps/desktop/src/index.css` over the real token values
in `apps/desktop/src/themes.css`, sampled 121×121 (401×401 during exploration — same results to
two decimals). No screenshots. No running app. Nothing eyeballed.
**Files changed:** `apps/desktop/src/themes.css`, `apps/desktop/src/index.css`,
`apps/desktop/src/themes.tokens.test.ts`, plus the new ticket `LUM-0180`.
No `.tsx` file was touched (they are owned by a concurrent agent).

---

## 1. The relayed cause was directionally right and materially wrong

**Relayed:** "`pulse-shell-bg` lacks `canvas-fill`, so the Pulse surface paints a different
background than the one the guard measures against." Failing combinations: daybreak/ember 2.91:1,
meadow 3.08:1.

**Verified independently — the mechanism is real:**

| surface | daybreak/ember ring |
|---|---|
| `main .app-canvas` (bg-deep + auras + **canvas-fill** + sheen) | 3.41:1 |
| `.pulse-shell-bg` (bg-deep + auras, **no canvas-fill**) | 2.91:1 |

So yes — `--lumen-canvas-fill` (white @ 0.78 on daybreak) is what lifts the main window over the
line, and its absence in Pulse is what drops ember below it. The 2.91:1 and 3.08:1 figures
reproduce exactly, as does W42's worst-point `rgb(244.0 227.5 239.9)`.

**But `.pulse-shell-bg` is not the worst case, and the failure count was wrong.**

`Pulse.tsx` renders the error banner and the plan notice as a **tinted status pill**
(`--lumen-status-live-bg` / `--lumen-status-warn-bg`), each containing a dismiss button. The pill's
padding (`px-3 py-2` = 12/8 px) is wider than `outline-offset: 2px` plus the 2 px ring, so the
*entire* ring lands on the pill fill. On a light canvas a tinted fill composites **darker** than the
bare shell. That is the real floor:

| reachable Pulse backdrop | daybreak/ember ring |
|---|---|
| `.pulse-hud` (glass-fill-strong @ 82%) | 3.28:1 |
| disclosure bar / transcript panel (`glass-fill`) | 3.25:1 |
| bare `.pulse-shell-bg` | **2.91:1** ← what W42 reported |
| `--lumen-status-warn-bg` pill | 2.55:1 |
| `--lumen-status-live-bg` pill | **2.44:1** ← actual worst |

W42 understated the worst case by 0.47, and reported one failure where there are four.

**Bare `.pulse-shell-bg` is nonetheless genuinely reachable**, which I checked rather than assumed:
`components/PulseCaptureProgress.tsx:71` renders
`<div className="pulse-capture-progress flex h-7 shrink-0 items-center gap-2 overflow-hidden px-3">`
— **no background of any kind**. It is a 28 px strip of bare shell sitting directly above the
Details/Captions disclosure buttons, whose ring band (2–4 px outside the border box, with no
container padding to contain it) lands on that strip.

### Corrected failure count

Against the worst reachable Pulse backdrop, **4 of 20 combinations were below 3:1**, not 1 — and
daybreak/meadow at 3.08:1 is not a pass either; it fails at 2.58:1 on the pill. All four are
daybreak. All 15 dark combinations pass (worst 3.61:1, midnight/iris on the amber pill).

---

## 2. The fix

A dedicated `--lumen-focus-ring` token, separate from `--lumen-accent-from`. Rationale: the focus
ring has a contrast floor that the brand gradient does not, so binding them together forces a
choice between an accessible ring and the intended brand colour. Separating them means the ring can
be retuned without touching the accent — which is what keeps this out of LUM-0180's palette scope.

- Dark themes: `--lumen-focus-ring: var(--lumen-accent-from)` — they already clear the floor, so
  nothing changes visually in 15 of 20 combinations.
- daybreak: the same hue, one to two ramp stops deeper. Deeper is strictly better for a ring on a
  light canvas, and the hues stay distinct (deep indigo / deep teal-blue / burnt orange / deep
  green).

`themes.css` — `--lumen-focus-ring` declared in all four theme blocks and all four daybreak accent
variants (both coverage guards require the full token set, and they caught the omission).
`index.css` — all seven focus indicators migrated off `--lumen-accent-from`: lines 369, 387, 412,
413, 1805, 1858, 2103.

### Before / after — all 20 shipped combinations

"Pulse worst" = minimum over all five reachable Pulse backdrops above. **Floor is 3:1** (WCAG 2.2
SC 1.4.11, non-text contrast).

| # | theme / accent | ring before | Pulse before | ring after | Pulse after | Main after | verdict |
|---|---|---|---|---|---|---|---|
| 1 | midnight/iris | `#818cf8` | 3.61:1 | `#818cf8` (=accent) | 3.61:1 | 3.97:1 | pass |
| 2 | midnight/horizon | `#38bdf8` | 5.03:1 | `#38bdf8` (=accent) | 5.03:1 | 5.53:1 | pass |
| 3 | midnight/ember | `#fb923c` | 4.76:1 | `#fb923c` (=accent) | 4.76:1 | 5.24:1 | pass |
| 4 | midnight/meadow | `#34d399` | 5.60:1 | `#34d399` (=accent) | 5.60:1 | 6.17:1 | pass |
| 5 | midnight/mono | `#d4d4d8` | 7.29:1 | `#d4d4d8` (=accent) | 7.29:1 | 8.02:1 | pass |
| 6 | eclipse/iris | `#818cf8` | 4.72:1 | `#818cf8` (=accent) | 4.72:1 | 3.91:1 | pass |
| 7 | eclipse/horizon | `#38bdf8` | 6.58:1 | `#38bdf8` (=accent) | 6.58:1 | 5.44:1 | pass |
| 8 | eclipse/ember | `#fb923c` | 6.23:1 | `#fb923c` (=accent) | 6.23:1 | 5.15:1 | pass |
| 9 | eclipse/meadow | `#34d399` | 7.33:1 | `#34d399` (=accent) | 7.33:1 | 6.07:1 | pass |
| 10 | eclipse/mono | `#d4d4d8` | 9.54:1 | `#d4d4d8` (=accent) | 9.54:1 | 7.89:1 | pass |
| 11 | daybreak/iris | `#6366f1` | 3.06:1 | `#4338ca` indigo-700 | **5.42:1** | 7.57:1 | pass |
| 12 | daybreak/horizon | `#0284c7` | **2.81:1 FAIL** | `#075985` sky-800 | **5.19:1** | 7.24:1 | pass |
| 13 | daybreak/ember | `#ea580c` | **2.44:1 FAIL** | `#9a3412` orange-800 | **5.01:1** | 7.00:1 | pass |
| 14 | daybreak/meadow | `#059669` | **2.58:1 FAIL** | `#065f46` emerald-800 | **5.27:1** | 7.36:1 | pass |
| 15 | daybreak/mono | `#3f3f46` | 7.16:1 | `#3f3f46` (declared, unchanged) | 7.16:1 | 10.00:1 | pass |
| 16 | aurora/iris | `#22d3ee` | 5.73:1 | `#22d3ee` (=accent) | 5.73:1 | 5.96:1 | pass |
| 17 | aurora/horizon | `#38bdf8` | 4.83:1 | `#38bdf8` (=accent) | 4.83:1 | 5.02:1 | pass |
| 18 | aurora/ember | `#fb923c` | 4.57:1 | `#fb923c` (=accent) | 4.57:1 | 4.76:1 | pass |
| 19 | aurora/meadow | `#34d399` | 5.38:1 | `#34d399` (=accent) | 5.38:1 | 5.60:1 | pass |
| 20 | aurora/mono | `#d4d4d8` | 7.00:1 | `#d4d4d8` (=accent) | 7.00:1 | 7.28:1 | pass |

**0 of 20 fail. Worst-of-20 after = 3.61:1 (midnight/iris).** Every retuned daybreak combination
clears 5:1. Nothing regressed in the main window.

### Known limitation, stated rather than buried

This is a **colour-only** fix, so it holds only for the backdrops that exist today. A new tinted
surface darker than the status pills would silently re-break it — which is exactly how this defect
survived W29 and was mis-scoped in W42. The durable fix is a two-tone ring (accent outline +
contrasting inner halo), which is backdrop-independent. I did not bundle it because it restyles all
20 combinations and that is a design decision, not a contrast fix. The mitigation shipped instead is
the guard below, which recomputes rather than trusting a constant. Noted in `index.css` for whoever
adds the next Pulse surface.

---

## 3. The tokens guard now measures honestly

### What was wrong

`themes.tokens.test.ts` measured the daybreak speaker palette against `rgb(247 245 240)` — bare
`--lumen-bg-deep`, brighter than anything daybreak paints. It reported **0 failures**.

The palette was then tuned to that constant, and the tuning is legible: against the old background
the tokens cluster at **4.50, 4.51, 4.51, 4.52, 4.53 …** — derived to clear the guard by hundredths,
with no margin. That is the signature of a palette fitted to a test rather than to a product.

### What it does now

It composites the surface itself (`pulseExtremes`), enumerating every backdrop reachable in the
Pulse window from the shipped tokens and gradient geometry, and takes the luminance extremes —
exact, because contrast is monotonic in backdrop luminance on either side of the foreground.

### What it catches that it did not before

1. **The 30 sub-AA daybreak speaker tokens.** 0 → 30 detected.
2. **The focus ring, at all.** There was no focus-ring guard; the 3:1 claim lived only in a CSS
   comment, which is how it stayed wrong through two sessions. Now all 20 combinations are
   recomputed on every run.
3. **Tinted surfaces.** The old constants only ever modelled bg-deep or a glass fill. The status
   pills — the actual worst case — were in no guard's model.
4. **A drift-proof harness.** The regression anchor replays the pre-W46 `--lumen-accent-from` values
   and asserts they still reproduce `{iris 3.06, horizon 2.81, ember 2.44, meadow 2.58}`. If the
   compositing math ever drifts, that test fails and the green above stops meaning anything.

### It went red, and it was not papered over

| | |
|---|---|
| required | **4.5:1** (13 px bold is *not* WCAG large text — large is 18.66 px bold / 24 px regular, so no 3:1 allowance) |
| failing | **30 of 60** — 13 of 30 labels, 17 of 30 lines |
| measured | **4.00:1 – 4.42:1** |
| worst | `--lumen-speaker-line-6` `rgb(94 122 33)` = **4.00:1** |
| worst label | `--lumen-speaker-label-9` `rgb(35 130 27)` = **4.01:1** |
| backdrop | `rgb(244.0 227.5 239.9)` — centre of `--lumen-bg-aura-2` over `--lumen-bg-deep` |

Full set: labels 3–15, lines 1–17 — a contiguous arc across green→cyan, the expected signature of a
constant-lightness hue wheel on a light canvas.

The AA assertion is a **ratchet**, not a pass, and this distinction is load-bearing:

- The **test name states the debt**, so `30/60 … BELOW the required 4.5:1, measured 4.00-4.42:1` is
  printed in *passing* CI output. You cannot read the green without reading the failure count. The
  old guard's sin was hiding the number; this publishes it.
- A **hard 3:1 floor** is asserted separately and unconditionally.
- The debt **can only shrink**: no new token may drop below AA, the count may not grow, and the
  worst ratio may not regress below 4.00.
- `KNOWN_BELOW_AA` is deleted, not relaxed, when LUM-0180 lands.

I chose the ratchet over leaving the suite red because a permanently-red suite trains people to
ignore red — and because it would block the concurrent agent working in the same worktree. If the
owner wants CI red instead, delete `KNOWN_BELOW_AA` and assert `failing` is empty; the measurement
underneath is already honest either way.

### Both guards were mutation-tested

Green is worthless unless red is reachable. Verified by temporary mutation, then reverted:

- `--lumen-focus-ring: #9a3412` → `#ea580c` ⇒ `expected [ 'daybreak/ember #ea580c = 2.44:1' ] to
  deeply equal []`.
- `--lumen-speaker-label-20` → `rgb(200 200 120)` ⇒ both the 3:1 floor and the ratchet fired, naming
  `label-20 rgb(200 200 120) = 1.43:1`.

`themes.css` was restored from backup and re-verified green afterwards.

---

## 4. Test result

`npx vitest run --project desktop` — full suite:

```
Test Files  111 passed | 1 skipped (112)
     Tests  1033 passed | 1 skipped (1034)
```

`apps/desktop/src/themes.tokens.test.ts` alone — 12 tests, up from 6:

```
Test Files  1 passed (1)
     Tests  12 passed (12)
```

`npx biome check` clean on all three changed source files.

---

## 5. Not done — deliberately

- **The daybreak palette re-derivation.** Ticket `LUM-0180` filed in
  `docs/project/tickets/desktop-quality/`, status **Todo** (nothing in this arc has merged, so
  nothing is In Review).
- **The dark-theme speaker guard** still asserts against the hand-copied constant
  `DARK_WORST_BG = [43, 64, 83]`, which its own comment concedes is lenient for `.glass-strong`
  (11/60 at 4.44:1). Same class of defect as the daybreak guard, different surface. Flagged in
  LUM-0180 §Non-goals and in a code comment; `pulseExtremes` is the pattern to port it to.
- **The two-tone ring.** See §2.
- **`<main className="pulse-shell-bg" tabIndex={-1}>`** takes the bare-control focus ring at
  `outline-offset: 2px`, which draws it 2 px *outside* the shell — i.e. outside the window, where it
  is invisible. Separate defect (a focus indicator that cannot be seen), in a `.tsx` file I do not
  own. Not measured further.

## 6. Constraints honoured

No server bound. No `tauri dev`. No writes to `~/.lumen`. No git state-changing command — the only
`git` use was read-only status inspection. No `.tsx` file edited. Test results read from the vitest
summary line, never an exit code.
