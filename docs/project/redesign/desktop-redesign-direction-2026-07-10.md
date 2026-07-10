# Lumen Desktop — Redesign Direction (2026-07-10)

**Ticket:** LUM-0034 (phase F+) · **Skill:** ui-ux-pro-max (AI-Native UI) · **Inspiration cohort:**
Granola, Otter, Fathom, Fireflies, tl;dv, Krisp, Jamie (see `competitive-feature-deep-dive.md`).

> Goal: elevate the already-strong `--lumen-*` glass system + 5-surface IA to best-in-class, premium
> product quality. **Re-skin + elevate, not rewrite** (decision 2b87adaf) — reuse components/tokens.

## 1. Design language (validated by ui-ux-pro-max)

The recommended style for a live-transcription AI product is **AI-Native UI**: *streaming text, typing
indicators, ambient minimal chrome, pulse/reveal motion, conversational surfaces.* This **confirms Lumen's
existing direction** — the glass aesthetic + indigo→violet→fuchsia accent (`--lumen-accent-from #818cf8 →
via #a855f7 → to #d946ef`) already matches the recommended "AI purple + generation pink." So the redesign is
**refinement, not re-palette**:

- **Chrome recedes, content leads.** Reduce competing surfaces; let the live transcript + AI notes be the
  hero (Granola's signature move — near-chromeless notes canvas). Glass panels stay for structure, not
  decoration (anti-pattern: *excessive decoration*).
- **One primary action per surface** (`primary-action`). Live = the record/stop control; Library = new/open.
- **Motion conveys meaning, never decorates.** Streaming reveal for transcript, speaking-pulse for the active
  speaker, crossfade for partial→final, directional slide for route changes. All `prefers-reduced-motion`-gated.
- **Tabular numerals everywhere numbers change** (timers, durations, speaker counts) to stop layout shift.

## 2. Token additions (the verifiable foundation this ships)

A shared motion + rhythm vocabulary so every surface animates on the same rhythm (`motion-consistency`):

```css
/* Motion — one global rhythm (added to :root in themes.css) */
--lumen-motion-fast: 160ms;      /* micro-interactions: hover, press */
--lumen-motion-base: 240ms;      /* state changes: expand, reveal */
--lumen-motion-slow: 400ms;      /* route / hero transitions */
--lumen-ease-out: cubic-bezier(0.22, 1, 0.36, 1);   /* entering */
--lumen-ease-in:  cubic-bezier(0.4, 0, 1, 1);        /* exiting (≈65% of enter) */
--lumen-ease-spring: cubic-bezier(0.34, 1.56, 0.64, 1); /* press/pop */
```
Rules: enter `ease-out`, exit `ease-in` at ~65% duration (`exit-faster-than-enter`); transform/opacity only
(`transform-performance`); everything wrapped in `@media (prefers-reduced-motion: reduce) { … 0ms }`.

Typography: keep the system stack (premium, offline-safe — Linear/Things precedent), but formalize the scale
and add tabular figures for data:
```css
--lumen-text-tabular: "tnum" 1, "lnum" 1;   /* apply to timers/counts via font-feature-settings */
```

## 3. Per-surface elevation (mapped to the cohort)

### Live Meeting — the core moment (highest priority)
Borrow from **Granola** (chromeless, notes-forward), **Otter** (live speaker-labelled stream), **Krisp**
(calm audio status). Concretely:
- **Streaming transcript**: token/word reveal on final (`AI Interaction · Streaming`), partial tail
  crossfades to final (already partially done — `LiveTranscriptPartialLayer`); no spinner ever.
- **Active-speaker pulse**: the currently-speaking chip gets a subtle ambient pulse (opacity/scale ≤1.03,
  `--lumen-motion-base`), tied to the LUM-0068 acoustic turns — the identity work now feeds the UI.
- **Speaker identity states** surfaced inline (Recognised / Confirmed / Unidentified — `SpeakerIdentityLegend`
  already exists; make transcript chips share that vocabulary).
- **Recording status**: one calm, unmistakable state (rec dot uses `--lumen-rec`, tabular timer). Remove
  competing CTAs; stop/pause is the single primary control.
- **Notes-forward option**: a Granola-style "AI notes" pane that can take focus while the transcript recedes
  to a secondary column.

### Meetings Library — Otter/Fathom archive polish
- Card grid with meeting title, participants (speaker avatars), duration (tabular), language chip, and a
  1-line AI summary preview. Hover lifts via shadow token (no layout shift). Empty state is a feature.

### Speaker Studio — already elevated (phase E)
- Keep `SpeakerIdentityLegend` + first-run onboarding; add per-speaker voice-sample chips once the LUM-0068
  repair-queue IPC lands. This is where the diarization quality becomes visible to users.

### Automations — Zapier-lite clarity
- Rule cards (trigger → action) with clear state; borrow Fathom/tl;dv "share to CRM/Slack" affordances.

### Settings — progressive disclosure
- Group (Account · Capture · Language · Speakers · Privacy · Themes); privacy section echoes **Jamie**'s
  local-first framing (on-device acoustic identity, encrypted at rest — real differentiator to surface).

## 4. What ships in this pass vs. what follows

- **This pass (verifiable):** the motion/rhythm/tabular token layer (§2) + this direction doc + LUM-0034
  phase-F ticket scoping. Token changes are typecheck-/token-test-verifiable.
- **Follows (needs the running app for visual QA — owner-in-loop):** the per-surface component elevations
  (§3), driven surface-by-surface with `/design-review` screenshots, exactly as the IA phases C–E were.

## 4b. Competitor teardown synthesis (Granola/Otter/Fathom/Fireflies/tl;dv/Krisp/Jamie)

Full teardown researched 2026-07-10 (product pages, docs, 2025-26 reviews). **Strategic finding: six of
seven are light-mode-first; only Krisp (Feb 2026, admitted tech-debt) and Jamie ("awkward" contrast) attempt
dark. The unoccupied quadrant is MINIMAL + EDITORIAL + DARK-GLASS + CINEMATIC — "premium, calm, dark, crafted."
Lumen is already dark-glass; that register IS the differentiation.** And every rival's weakness is the same:
**degrading speaker labels** (Otter flips names↔"Speaker N"; Fireflies collapses to "Speaker 1/2" on system
audio). **Stable speaker identity is Lumen's wedge — exactly the LUM-0068 work now in production.**

Top patterns to borrow (ranked): (1) transcript-as-navigation, click-to-seek + active-line glow; (2) one-widget
two-states floating recorder (Jamie/Granola/Krisp — Lumen's Pulse window); (3) summary-first live surface, not a
caption firehose (Fathom); (4) two-tone authorship — user text bright, AI muted, one doc (Granola); (5) private
scratchpad separate from AI notes; (6) sectioned typed summaries with owners/deadlines + click-to-timestamp
(tl;dv/Fathom); (7) two-tier live UX = lean widget + rich main window (Krisp); (8) template picker w/ Auto
default, free re-view / paid regenerate (Fireflies — fits managed margin); (9) conversational cited search +
library-as-analytics (Fathom/tl;dv); (10) entity-organized library + rich filter bar + per-speaker
color+avatars (Granola/Krisp — fix the flat-label weakness).

Avoid: split Notes/Transcript tabs; degrading speaker labels; transcript in a separate window; weak library
(no sort/filter); wall-of-text summaries; sidebar bloat (≤5–6); buried export; dark mode as a bolt-on;
speaker-color competing with highlight/annotation color.

Visual system: near-black frosted base (Lumen midnight #07070b ✓); ONE high-chroma accent for all signaling +
a SEPARATE constrained speaker palette (Lumen has `--lumen-speaker-*` ✓); characterful display + neutral UI
sans (Granola's Quadrant/Melange logic); low, cinematic motion (streaming text, soft seek glow) — and it only
reads calm if it's actually snappy (a Tauri/Rust advantage). *Hex/type specs are directional — re-verify
against a live login before committing palette changes.*

**First implementation off this synthesis (committed):** per-speaker **`SpeakerAvatar`** (colour-coded
initials, reuses `--lumen-speaker-*`) shown in the live active-speaker chip — directly fixing the category's
#1 weakness with Lumen's identity wedge.

## 5. Non-negotiables (ui-ux-pro-max pre-delivery)
No emoji icons (SVG/Phosphor/Lucide); focus rings preserved; contrast ≥4.5:1 in all three themes; hover/press
150–300ms; `prefers-reduced-motion` respected; one icon family + stroke width; tabular numerals for data.

## 6. Configurable Liquid Glass (SHIPPED 2026-07-10, owner directive)

Owner directive superseding decision 2b87adaf's "re-skin only" boundary: the glass system is now
**user-configurable**, grounded in a fresh web-research pass on Apple's Liquid Glass (WWDC25 material
anatomy: highlight/shadow/illumination; the beta-3 "default frosted, clear opt-in" correction; the
Reduce-Transparency → Increase-Contrast degradation ladder) and appearance-settings patterns from
Warp/Raycast/Linear/Vivaldi.

**What shipped (all synced across Main/Pulse/overlay via `settings-changed`, like theme):**
- **Material**: `.glass`/`.glass-strong` gained the Liquid Glass anatomy — diagonal specular sheen
  (`--lumen-glass-sheen`, background-image so absolutely-positioned glass never breaks), bottom rim
  (`--lumen-glass-rim`), existing top inset + blur/saturate. WebKit-safe; no pseudo-elements.
- **Glass level** (`Settings.glassLevel`, `data-glass` on `<html>`): off / subtle / standard / prominent.
  "Off" = the accessibility rung (opaque `--lumen-glass-fill-opaque`, zero blur) mirroring macOS Reduce
  Transparency; the OS preference always outranks the in-app choice via
  `prefers-reduced-transparency` / `prefers-contrast` media queries.
- **Transparency** (`Settings.panelTransparency` 0-100, default 50): a fill-alpha multiplier
  (`--lumen-glass-alpha-mult`, inline on `<html>`); glass fills are authored as
  `rgb(… / calc(base * mult))`. Slider midpoint = authored look exactly, so existing users see zero
  change; clear end is bounded (mult 0.35) so text always keeps a tint film (WCAG over unknown backdrops).
- **Accent presets** (`Settings.accent`, `data-accent`): iris (authored default) / horizon / ember /
  meadow / mono — each overrides the accent triple + glow + input focus ring, with deeper daybreak
  variants for light-canvas contrast.
- **Aurora theme**: fourth theme (deep ocean-navy + cyan auras + teal→blue→indigo accent), full token
  contract enforced by `themes.tokens.test.ts`.
- **Settings → Appearance**: ThemePicker (5 tiles) + glass segmented control + transparency slider
  (disabled at glass=off) + accent swatches; live preview writes the same attributes ThemeProvider owns.

**Deliberately NOT changed:** the 5-surface nav naming/placement (Live · Meetings · Speakers ·
Automations · Settings) — redesigned + locked this cycle (phases C–E, `Sidebar.nav.test.ts`), and the
competitor synthesis's #1 avoid is sidebar churn/bloat. Per-surface elevation continues per §3/§4
with owner-in-loop `/design-review` screenshots.
