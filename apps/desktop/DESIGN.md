# Lumen Desktop — Design System

The single source of truth for the Lumen desktop UI (LUM-0034). Everything is
**token-driven** so themes + the user-configurable appearance settings flow
through automatically. If you're adding UI, adopt the kit and the tokens below;
do not hardcode colors, sizes, or headers.

Companion docs: `docs/project/redesign/desktop-redesign-direction-2026-07-10.md`
(direction), `docs/project/redesign/surface-layout-recipes-2026-07-10.md`
(per-surface layout recipes), `docs/project/redesign/competitive-feature-deep-dive.md`.

## 1. Design language

**AI-Native App UI, dark-first, Apple Liquid Glass.** Calm surface hierarchy,
minimal chrome, content leads and chrome recedes. Glass is for the *navigation /
control layer* (sidebar, cards, popovers, the Pulse recorder), never for the
content layer where legibility must win. One primary action per surface.

The whole look is **user-configurable** (Settings → Appearance): theme, glass
intensity, panel transparency, accent. Never assume a fixed palette.

## 2. Tokens (`src/themes.css`)

Everything visual reads a `--lumen-*` CSS variable. The four theme blocks
(`:root[data-theme="…"]`) define the same token contract — enforced by
`src/themes.tokens.test.ts` (every theme must define every token).

- **Backdrop:** `--lumen-bg-deep`, `--lumen-bg-aura-1..3`, `--lumen-noise-opacity`
- **Glass material:** `--lumen-glass-fill(-strong)`, `-border(-strong)`,
  `-blur(-strong)`, `-saturate(-strong)`, `-shadow(-strong)`, `-inset(-strong)`,
  `-sheen(-strong)`, `-rim`, `-fill-opaque` (the a11y "off" rung). Fills are
  authored as `rgb(… / calc(base * var(--lumen-glass-alpha-mult)))` so the
  transparency slider scales them.
- **Text:** `--lumen-text-primary | secondary | tertiary | muted` (decreasing
  emphasis). See the contrast floor in §6.
- **Accent:** `--lumen-accent-from | via | to | glow`. NEVER hardcode
  indigo/violet/fuchsia — read these. Accent presets override them via
  `:root[data-accent="…"]`.
- **Status:** `--lumen-status-{live,warn,success,info}-{bg,text,border}`,
  `--lumen-rec`, danger-hover.
- **Speaker palette:** `--lumen-speaker-line-N` / `-label-N` (30-slot hue wheel)
  — shared by transcript lines, chips, and `SpeakerAvatar` so a voice keeps one
  color everywhere.
- **Motion:** `--lumen-motion-{fast,base,slow}` (160/240/400ms),
  `--lumen-ease-{out,in,spring}`. Enter `ease-out`, exit `ease-in` at ~65% the
  duration. Animate transform/opacity only. All motion is
  `prefers-reduced-motion`-gated (global safety net in themes.css + per-utility).
- **Rhythm:** `--lumen-space-1..12` (4/8 scale), `--lumen-tracking-*`,
  `--lumen-text-tabular` (tabular figures for anything that counts up).

## 3. Themes + configurable appearance

- **Themes** (`data-theme`): `midnight` (default dark glass), `eclipse` (pure
  black), `daybreak` (light cream), `aurora` (ocean-navy). `system` follows the OS.
- **Glass level** (`data-glass`): `off | subtle | standard | prominent`. "off"
  is the accessibility rung — opaque panels, zero blur. OS
  `prefers-reduced-transparency` / `prefers-contrast` always outrank the choice.
- **Transparency** (`--lumen-glass-alpha-mult`, written inline on `<html>`):
  0–100 slider → fill-alpha multiplier. Midpoint (50) = the authored look;
  the clear end is bounded so text keeps a tint film (WCAG over unknown backdrops).
- **Accent** (`data-accent`): `iris` (default) | `horizon` | `ember` | `meadow` |
  `mono`, with deeper daybreak variants for light-canvas contrast.

Applied by `ThemeProvider` + `lib/documentTheme.ts` (`applyDocumentAppearance`),
synced across every webview (Main / Pulse / Overlay) via the `settings-changed`
event. Persisted in Rust `Settings` (`glass_level` / `panel_transparency` /
`accent`).

## 4. Shared UI kit (`src/components/ui/`)

Adopt these instead of ad-hoc inline styles:

- **`PageHeader`** — every routed page's header (display title + subtitle +
  optional actions/icon). No bespoke `<h1 className="text-2xl font-bold">`.
- **`GlassCard`** — the canonical rounded glass surface; `strong` = heavier
  material, `interactive` = hover-lift (transform-only, reduced-motion gated).
- **`Section`**, **`Segmented`** (radiogroup), **`Pill`** (status tones),
  **`EmptyState`** (never a dead end — carries a CTA), **`Stat`**, **`Button`**
  (`primary` = the one accent-gradient CTA per surface; secondary/ghost/danger).

Supporting CSS utilities: `.glass` / `.glass-strong` (Liquid Glass material),
`.lumen-card-interactive`, `.lumen-btn-primary`, `.lumen-page-active`,
`.lumen-interactive-hover`, `.lumen-pill-*`, `.lumen-tab-*`, `.lumen-tabular-nums`.

## 5. Non-negotiable rules

1. **No hardcoded brand colors.** Read `--lumen-accent-*` (and status/speaker
   tokens). A repo grep for `from-indigo` / `accent-indigo` / `#6366f1` etc. in
   app code must return zero.
2. **`PageHeader` on every page** — the exceptions are contextual card titles in
   sign-in / first-run, and the **Live landing**, whose hero is a dominant bento
   tile (a "cockpit" poster, not a titled document) carrying the display title +
   the one primary Record action inline.
3. **One primary action per surface** — the accent-gradient `Button variant="primary"`.
4. **Motion conveys meaning, never decorates**; transform/opacity only;
   `prefers-reduced-motion` respected.
5. **Tabular numerals** on timers, durations, counts (no layout shift).
6. **No AI-slop:** no 3-column icon-in-circle feature grid, no decorative
   blobs/wavy dividers, no emoji-as-UI, no colored-left-border cards, no
   "centered everything," no uniform bubbly radius.
7. **Speaker identity is colored + stable** (`SpeakerAvatar` + the speaker
   palette) — never a flat "Speaker N" text label.

## 6. Accessibility floor

- Body text ≥ 4.5:1, large text ≥ 3:1, in **all four themes**. "Large" is the
  WCAG definition and nothing looser: **18.66 px bold (14 pt) or 24 px regular
  (18 pt)**. 13 px bold is *not* large text — it needs 4.5:1. Do not grant the
  3:1 allowance to a bold small label; that error shipped once already
  (LUM-0134, corrected under LUM-0164).
- **Every ratio in this repo must name its backdrop.** A number without a surface
  is unfalsifiable, and this section has already shipped one wrong claim for want
  of that. The four surfaces that matter (see `index.css`):
  **P** `pulse-shell-bg` = `bg-deep` + auras, *no canvas, no glass* (Pulse
  window; invariant to `data-glass`); **M** `.app-bg` + `.app-canvas`;
  **Mg** M + `.glass`; **Ms** M + `.glass-strong`. Also state whether the aura
  layers are modelled as *all three overlapping* (a pessimistic upper bound — the
  three gradient centres cannot coincide) or as the *reachable* maximum from the
  real gradient geometry, and which `--lumen-glass-alpha-mult` (0.35–1.8,
  default 1.0) was used.
- `--lumen-text-muted` is **not** an accessible text colour, on any surface, in
  any theme. Re-measured 2026-07-29 (W42) at `mult=1` against the *reachable*
  worst backdrop of each surface — midnight / eclipse / daybreak / aurora:
  P **3.70 / 3.77 / 2.90 / 3.32**, M **3.78 / 3.83 / 3.01 / 3.37**,
  Mg **3.47 / 3.56 / 3.02 / 3.05**, Ms **3.25 / 3.27 / 3.03 / 2.85**.
  It never reaches 4.5:1 anywhere — not even over bare `--lumen-bg-deep` with no
  auras at all (3.74 / 3.66 / 2.98 / 3.44) — and it drops below even 3:1 in
  **two** themes (daybreak on P, aurora on Ms). Two earlier versions of this line
  were wrong in opposite directions: the first claimed muted "still clears ~3:1",
  and its correction said it fails 3:1 "in one theme". Use
  `--lumen-text-secondary` for anything a user reads.
- Focus-visible rings on every interactive element; never `outline: none` without
  a replacement. The ring is `--lumen-accent-from` at full opacity with
  `outline-offset: 2px`, so it is measured against the *backdrop*, not the
  control. It clears WCAG 1.4.11 (3:1) on M/Mg/Ms for all 4 themes × 5 accent
  presets, but **not on P**: daybreak + `ember` measures **2.91:1** and
  daybreak + `meadow` **3.08:1** in the Pulse window, which has no canvas-fill to
  lift the backdrop. See `index.css` §focus ring.
- Glass degrades: `data-glass="off"` and OS reduce-transparency / increase-
  contrast make panels opaque; reduced-motion neutralizes transforms.
- Touch/click targets and `cursor: pointer` on everything clickable.

## 7. Design QA harness

Preview the frontend in a plain browser (no full `tauri dev` build) via the dev
Tauri mock (`src/lib/devBrowserMock.ts`, dev-only + no-Tauri-guarded — never in
prod). `.claude/launch.json` runs Vite; the mock returns sample sessions +
speakers so populated states render. Good for token/contrast/component checks;
use the real `tauri dev` app for true 1280px desktop-layout review (the mcp
preview pane is fixed ~577px).
