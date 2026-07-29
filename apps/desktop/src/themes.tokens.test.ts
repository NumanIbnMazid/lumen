import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

function parseThemeBlocks(css: string): Map<string, Set<string>> {
  const blocks = new Map<string, Set<string>>();
  const re = /:root\[data-theme="([^"]+)"\]\s*\{([\s\S]*?)\}/g;
  let match: RegExpExecArray | null = re.exec(css);
  while (match) {
    const theme = match[1] ?? '';
    const body = match[2] ?? '';
    const vars = new Set<string>();
    const varRe = /--([a-z0-9-]+)\s*:/gi;
    let varMatch: RegExpExecArray | null = varRe.exec(body);
    while (varMatch) {
      const name = varMatch[1];
      if (name) vars.add(`--${name}`);
      varMatch = varRe.exec(body);
    }
    if (theme) blocks.set(theme, vars);
    match = re.exec(css);
  }
  return blocks;
}

describe('theme token coverage', () => {
  it('ensures each theme defines the full token contract', () => {
    const here = dirname(fileURLToPath(import.meta.url));
    const path = resolve(here, 'themes.css');
    const css = readFileSync(path, 'utf8');
    const blocks = parseThemeBlocks(css);
    expect(blocks.size).toBeGreaterThan(0);

    const allTokens = new Set<string>();
    for (const vars of blocks.values()) {
      for (const v of vars) allTokens.add(v);
    }

    const missingByTheme: Record<string, string[]> = {};
    for (const [theme, vars] of blocks.entries()) {
      const missing = [...allTokens].filter((v) => !vars.has(v)).sort();
      if (missing.length) missingByTheme[theme] = missing;
    }

    expect(missingByTheme).toEqual({});
  });
});

// Accent presets (`data-accent`) are a second, independent token axis layered on
// top of the theme. Each preset re-declares the accent ramp; a light (`daybreak`)
// canvas needs deeper stops, so every preset also ships a paired daybreak
// override. A preset that omits a token — or ships a base block with no daybreak
// pair — silently breaks that accent on one canvas with no error. This guards
// both, mirroring the theme-completeness contract above.
function parseAccentBlocks(css: string, re: RegExp): Map<string, Set<string>> {
  const blocks = new Map<string, Set<string>>();
  let match: RegExpExecArray | null = re.exec(css);
  while (match) {
    const name = match[1] ?? '';
    const body = match[2] ?? '';
    const vars = new Set<string>();
    const varRe = /--([a-z0-9-]+)\s*:/gi;
    let v: RegExpExecArray | null = varRe.exec(body);
    while (v) {
      if (v[1]) vars.add(`--${v[1]}`);
      v = varRe.exec(body);
    }
    if (name) blocks.set(name, vars);
    match = re.exec(css);
  }
  return blocks;
}

describe('accent preset coverage', () => {
  const here = dirname(fileURLToPath(import.meta.url));
  const css = readFileSync(resolve(here, 'themes.css'), 'utf8');
  // Base preset block: `:root[data-accent="x"]` (data-accent is the FIRST attr,
  // so the daybreak variant `:root[data-theme="daybreak"][data-accent=...]` is
  // excluded by the `:root\[data-accent` anchor).
  const base = parseAccentBlocks(css, /:root\[data-accent="([^"]+)"\]\s*\{([\s\S]*?)\}/g);
  const light = parseAccentBlocks(
    css,
    /:root\[data-theme="daybreak"\]\[data-accent="([^"]+)"\]\s*\{([\s\S]*?)\}/g
  );

  it('defines multiple accent presets with paired daybreak variants', () => {
    expect(base.size).toBeGreaterThan(1);
    // Every base preset has a daybreak light override, and vice versa (no orphans).
    expect([...base.keys()].sort()).toEqual([...light.keys()].sort());
  });

  it('every base accent preset declares the full accent-token contract', () => {
    const all = new Set<string>();
    for (const vars of base.values()) for (const v of vars) all.add(v);
    const missing: Record<string, string[]> = {};
    for (const [name, vars] of base.entries()) {
      const gap = [...all].filter((v) => !vars.has(v)).sort();
      if (gap.length) missing[name] = gap;
    }
    expect(missing).toEqual({});
  });

  it('every daybreak accent variant declares the same token set', () => {
    const all = new Set<string>();
    for (const vars of light.values()) for (const v of vars) all.add(v);
    const missing: Record<string, string[]> = {};
    for (const [name, vars] of light.entries()) {
      const gap = [...all].filter((v) => !vars.has(v)).sort();
      if (gap.length) missing[name] = gap;
    }
    expect(missing).toEqual({});
  });
});

// ─── Shared contrast + surface compositing ─────────────────────────────────
// Every contrast guard below composites the REAL shipped surface rather than
// asserting against a hand-copied constant. The constants are what went wrong
// before: three separate guards each picked a background by hand, and two of
// the three picked one the product never paints (see the daybreak block).
//
// The gradient geometry mirrors `index.css` verbatim. CSS interpolates gradient
// stops with premultiplied alpha, so `COLOR -> transparent` holds the rgb
// constant and ramps only the alpha — that is why `alphaAt` returns an alpha
// and reuses the stop's rgb.
const toLinear = (c: number) => {
  const s = c / 255;
  return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
};
const luminance = (rgb: readonly number[]) =>
  0.2126 * toLinear(rgb[0] ?? 0) + 0.7152 * toLinear(rgb[1] ?? 0) + 0.0722 * toLinear(rgb[2] ?? 0);
const contrast = (a: readonly number[], b: readonly number[]) => {
  const [l1, l2] = [luminance(a), luminance(b)];
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
};

function readCss(): string {
  const here = dirname(fileURLToPath(import.meta.url));
  return readFileSync(resolve(here, 'themes.css'), 'utf8');
}
function themeBody(css: string, theme: string): string {
  const i = css.indexOf(`:root[data-theme="${theme}"] {`);
  if (i < 0) throw new Error(`no theme block for ${theme}`);
  const start = css.indexOf('{', i) + 1;
  return css.slice(start, css.indexOf('\n}', start));
}
function blockAfter(css: string, selector: string): string | null {
  const i = css.indexOf(selector);
  if (i < 0) return null;
  const start = css.indexOf('{', i) + 1;
  return css.slice(start, css.indexOf('}', start));
}
function token(body: string, name: string): string | null {
  return body.match(new RegExp(`--lumen-${name}:\\s*([^;]+);`))?.[1]?.trim() ?? null;
}

type Rgba = { rgb: number[]; a: number };
function parseColor(raw: string): Rgba {
  const s = raw.trim();
  const hex = s.match(/^#([0-9a-f]{6})$/i);
  if (hex?.[1]) {
    const n = Number.parseInt(hex[1], 16);
    return { rgb: [(n >> 16) & 255, (n >> 8) & 255, n & 255], a: 1 };
  }
  const fn = s.match(/^rgba\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)\s*\)$/);
  if (fn) return { rgb: [+(fn[1] ?? 0), +(fn[2] ?? 0), +(fn[3] ?? 0)], a: +(fn[4] ?? 1) };
  const sp = s.match(/^rgb\(\s*([\d.]+)\s+([\d.]+)\s+([\d.]+)\s*(?:\/\s*(.+?))?\s*\)$/);
  if (sp) {
    let a = 1;
    const alpha = sp[4]?.trim();
    if (alpha) {
      // `calc(X * var(--lumen-glass-alpha-mult))` — mult defaults to 1 and the
      // user slider only ever LOWERS the fill, which on daybreak means a darker
      // (worse) backdrop; mult=1 is therefore not automatically conservative.
      // The guards below sample the fill-free surface too, which is the mult=0
      // limit, so the reachable extreme is covered either way.
      const calc = alpha.match(/^calc\(\s*([\d.]+)\s*\*\s*var\(--lumen-glass-alpha-mult\)\s*\)$/);
      a = calc?.[1] ? +calc[1] : +alpha;
    }
    return { rgb: [+(sp[1] ?? 0), +(sp[2] ?? 0), +(sp[3] ?? 0)], a };
  }
  throw new Error(`themes.css: unparsed colour ${raw}`);
}
const over = (src: readonly number[], a: number, dst: readonly number[]) => [
  (src[0] ?? 0) * a + (dst[0] ?? 0) * (1 - a),
  (src[1] ?? 0) * a + (dst[1] ?? 0) * (1 - a),
  (src[2] ?? 0) * a + (dst[2] ?? 0) * (1 - a),
];

type Radial = { key: string; rx: number; ry: number; cx: number; cy: number; stop: number };
// index.css `.pulse-shell-bg` (first-listed paints on top, so this list is
// reversed at composite time).
const PULSE_AURAS: Radial[] = [
  { key: 'bg-aura-1', rx: 0.95, ry: 0.7, cx: 0.5, cy: -0.15, stop: 0.58 },
  { key: 'bg-aura-2', rx: 0.75, ry: 0.5, cx: 1.0, cy: 0.35, stop: 0.52 },
  { key: 'bg-aura-3', rx: 0.7, ry: 0.45, cx: 0.0, cy: 0.95, stop: 0.48 },
];
function auraAlpha(g: Radial, u: number, v: number, a0: number): number {
  const d = Math.hypot((u - g.cx) / g.rx, (v - g.cy) / g.ry);
  return d >= g.stop ? 0 : a0 * (1 - d / g.stop);
}

const GRID = 121; // 121x121 over the real geometry; extrema are smooth to <0.01

/**
 * Every backdrop a focus ring or speaker glyph can reach in the PULSE window,
 * returned as the darkest and brightest composited pixel of each surface.
 * Contrast is monotonic in backdrop luminance on either side of the
 * foreground, so the true worst case is always one of these two extremes.
 */
type Extreme = { darkest: number[]; brightest: number[] };
function pulseExtremes(css: string, theme: string): Record<string, Extreme> {
  const body = themeBody(css, theme);
  const deep = parseColor(token(body, 'bg-deep') ?? '#000').rgb;
  const auras = [...PULSE_AURAS]
    .reverse()
    .map((g) => ({ g, c: parseColor(token(body, g.key) ?? '') }));
  // `.pulse-shell-bg` carries NO canvas-fill. The surfaces layered on it are the
  // HUD/disclosure glass and the two status-pill fills; the pill fills are
  // TINTED and composite darker than the bare shell on a light canvas, which is
  // what the pre-W46 analysis missed.
  const hudStrong = parseColor(token(body, 'glass-fill-strong') ?? '');
  const overlays: Record<string, Rgba | null> = {
    // bare shell — a real backdrop (PulseCaptureProgress paints no fill at all)
    // and simultaneously the alpha-mult=0 limit of every glass surface below.
    'pulse-shell-bg': null,
    'pulse-hud': { rgb: hudStrong.rgb, a: hudStrong.a * 0.82 }, // color-mix(... 82%)
    'glass-fill panel': parseColor(token(body, 'glass-fill') ?? ''),
    'status-live pill': parseColor(token(body, 'status-live-bg') ?? ''),
    'status-warn pill': parseColor(token(body, 'status-warn-bg') ?? ''),
  };

  const out: Record<string, Extreme> = {};
  for (const [name, ov] of Object.entries(overlays)) {
    let darkest: number[] | null = null;
    let brightest: number[] | null = null;
    for (let i = 0; i < GRID; i++) {
      const v = i / (GRID - 1);
      for (let j = 0; j < GRID; j++) {
        const u = j / (GRID - 1);
        let c: number[] = deep;
        for (const { g, c: col } of auras) {
          const a = auraAlpha(g, u, v, col.a);
          if (a > 0) c = over(col.rgb, a, c);
        }
        if (ov) c = over(ov.rgb, ov.a, c);
        if (!darkest || luminance(c) < luminance(darkest)) darkest = c;
        if (!brightest || luminance(c) > luminance(brightest)) brightest = c;
      }
    }
    out[name] = { darkest: darkest ?? deep, brightest: brightest ?? deep };
  }
  return out;
}

/** Worst contrast of `fg` against the named reachable Pulse backdrops. */
function worstInPulse(
  fg: readonly number[],
  extremes: Record<string, Extreme>,
  only?: readonly string[]
): number {
  let worst = Number.POSITIVE_INFINITY;
  for (const [name, e] of Object.entries(extremes)) {
    if (only && !only.includes(name)) continue;
    worst = Math.min(worst, contrast(fg, e.darkest), contrast(fg, e.brightest));
  }
  return worst;
}

// Speaker glyphs render in the transcript list, never inside a status pill, so
// their reachable backdrops are the transcript panel's glass fill and — as the
// alpha-mult=0 limit — the bare shell. Using the pill surfaces here would be
// over-strict in the opposite direction, which is its own kind of dishonesty.
const SPEAKER_SURFACES = ['pulse-shell-bg', 'glass-fill panel'] as const;

// ─── Focus ring (WCAG 1.4.11 Non-text Contrast, 3:1) ───────────────────────
// LUM-0164 / W29 asserted "all 20 shipped combinations pass". That was measured
// on the MAIN window only. The Pulse window has no `--lumen-canvas-fill` to
// lift its backdrop, and W42 caught that — but W42 then named `.pulse-shell-bg`
// (daybreak/ember 2.91:1) as the worst case, which is also wrong: the dismiss
// buttons in the Pulse error banner and plan notice sit inside a TINTED status
// pill that composites darker still, where daybreak/ember measured 2.44:1.
// Four of twenty failed 3:1, not one.
//
// This guard exists so the number can never again be asserted from a constant.
// It composites the shipped gradient geometry and checks the ring token that
// the CSS actually resolves, for all 4 themes x 5 accent presets.
describe('focus-ring contrast (WCAG 1.4.11)', () => {
  const THEMES = ['midnight', 'eclipse', 'daybreak', 'aurora'] as const;
  const ACCENTS = ['iris', 'horizon', 'ember', 'meadow', 'mono'] as const;

  /** Resolve `--lumen-focus-ring` through the real cascade for one combination. */
  function resolveRing(css: string, theme: string, accent: string): string {
    if (theme === 'daybreak' && accent !== 'iris') {
      const v = token(
        blockAfter(css, `:root[data-theme="daybreak"][data-accent="${accent}"]`) ?? '',
        'focus-ring'
      );
      if (v) return v;
    }
    const themed = token(themeBody(css, theme), 'focus-ring');
    if (themed && !themed.includes('var(')) return themed;
    // Ring follows the accent: resolve accent-from the same way the cascade does.
    if (accent === 'iris') return token(themeBody(css, theme), 'accent-from') ?? '';
    return token(blockAfter(css, `:root[data-accent="${accent}"]`) ?? '', 'accent-from') ?? '';
  }

  it('every theme x accent combination clears 3:1 on every reachable Pulse backdrop', () => {
    const css = readCss();
    const failures: string[] = [];
    let checked = 0;
    for (const theme of THEMES) {
      const extremes = pulseExtremes(css, theme);
      for (const accent of ACCENTS) {
        const raw = resolveRing(css, theme, accent);
        expect(raw, `${theme}/${accent} has no resolvable --lumen-focus-ring`).toBeTruthy();
        const ratio = worstInPulse(parseColor(raw).rgb, extremes);
        checked += 1;
        if (ratio < 3) failures.push(`${theme}/${accent} ${raw} = ${ratio.toFixed(2)}:1`);
      }
    }
    expect(checked).toBe(20); // all 20 shipped combinations, not a sample
    expect(failures).toEqual([]);
  });

  // Regression anchor. Before W46 the ring was `--lumen-accent-from`; replaying
  // those exact stops through this same harness must still reproduce the four
  // failures, otherwise the harness has drifted and its green means nothing.
  it('reproduces the pre-W46 failures when replaying --lumen-accent-from as the ring', () => {
    const css = readCss();
    const extremes = pulseExtremes(css, 'daybreak');
    const before: Record<string, string> = {
      iris: '#6366f1',
      horizon: '#0284c7',
      ember: '#ea580c',
      meadow: '#059669',
    };
    const measured = Object.fromEntries(
      Object.entries(before).map(([k, hex]) => [
        k,
        Number(worstInPulse(parseColor(hex).rgb, extremes).toFixed(2)),
      ])
    );
    expect(measured).toEqual({ iris: 3.06, horizon: 2.81, ember: 2.44, meadow: 2.58 });
  });
});

// Speaker colours are TEXT on the light `daybreak` canvas: `--lumen-speaker-label-*`
// paints the speaker NAME, `--lumen-speaker-line-*` paints the transcript BODY text
// (see transcript.ts labelStyle/lineStyle). The palette is a hue wheel at constant
// lightness, so the green→cyan arc read too light — 13 labels + 14 lines originally
// failed WCAG AA (as low as 1.98:1), making names/content hard to read. Guard both
// families against the light bg so a future palette edit can't silently reintroduce
// an unreadable colour.
//
// W46 — THIS GUARD USED TO LIE, AND THE LIE IS WHY THE PALETTE LOOKS "FIXED".
//
// It measured against the bare `--lumen-bg-deep` constant rgb(247 245 240),
// which is BRIGHTER than any point daybreak actually paints. Every token was
// then tuned until it cleared 4.5:1 against THAT — and the tuning shows: on the
// old constant the palette clusters at 4.50, 4.51, 4.51, 4.52 …, i.e. derived
// to the guard, not to the product. Against the backdrop daybreak really
// paints, the same tokens are 4.00–4.11:1. The guard reported 0 failures where
// the product has 30.
//
// It now composites the real surface. On the reachable worst Pulse backdrop —
// rgb(244.0 227.5 239.9), the centre of `--lumen-bg-aura-2` over bg-deep, with
// no canvas-fill to lift it and `.pulse-live-captions` forcing the rows
// transparent (index.css) — 30 of the 60 daybreak speaker tokens fail AA.
//
//   required     4.5:1  (13 px bold is NOT WCAG large text; large is 18.66 px
//                        bold / 24 px regular, so no 3:1 allowance applies)
//   failing      30 of 60  (13 of 30 labels, 17 of 30 lines)
//   measured     4.00:1 (line-6, rgb(94 122 33)) … 4.42:1 (line-17)
//   worst label  4.01:1 (label-9, rgb(35 130 27))
//
// Fixing that is a palette re-derivation, tracked as LUM-0180 — deliberately
// NOT bundled here. Until it lands this is a RATCHET, not a pass: the debt is
// enumerated below and can only shrink. It is not the old leniency wearing a
// new coat — the old guard hid the number, this one publishes it in the test
// name and fails the moment a 31st token joins or the worst gets worse.
describe('daybreak speaker-colour contrast (WCAG AA)', () => {
  // The 30 tokens measured below 4.5:1 on the real backdrop (W46, 2026-07-29).
  // DELETE this list, and the ratchet with it, when LUM-0180 lands.
  const KNOWN_BELOW_AA = new Set([
    'label-10',
    'label-11',
    'label-12',
    'label-13',
    'label-14',
    'label-15',
    'label-3',
    'label-4',
    'label-5',
    'label-6',
    'label-7',
    'label-8',
    'label-9',
    'line-1',
    'line-10',
    'line-11',
    'line-12',
    'line-13',
    'line-14',
    'line-15',
    'line-16',
    'line-17',
    'line-2',
    'line-3',
    'line-4',
    'line-5',
    'line-6',
    'line-7',
    'line-8',
    'line-9',
  ]);
  const RECORDED_WORST = 4.0;

  function measure() {
    const css = readCss();
    const extremes = pulseExtremes(css, 'daybreak');
    const body = themeBody(css, 'daybreak');
    const re = /--lumen-speaker-(label|line)-(\d+):\s*rgb\((\d+)\s+(\d+)\s+(\d+)\)/g;
    const rows: { name: string; rgb: number[]; ratio: number }[] = [];
    for (let m = re.exec(body); m; m = re.exec(body)) {
      const rgb = [Number(m[3]), Number(m[4]), Number(m[5])];
      rows.push({
        name: `${m[1]}-${m[2]}`,
        rgb,
        ratio: worstInPulse(rgb, extremes, SPEAKER_SURFACES),
      });
    }
    return rows;
  }

  it('parses both 30-colour families off the shipped daybreak block', () => {
    expect(measure()).toHaveLength(60);
  });

  // Absolute floor. AA is out of reach until the palette is re-derived, but
  // nothing may fall below the 3:1 non-text floor in the meantime — that would
  // be a new defect, not the known debt.
  it('no daybreak speaker colour falls below 3:1 on the real Pulse backdrop', () => {
    const below = measure()
      .filter((r) => r.ratio < 3)
      .map((r) => `${r.name} rgb(${r.rgb.join(' ')}) = ${r.ratio.toFixed(2)}:1`);
    expect(below).toEqual([]);
  });

  it('RATCHET (not a pass): exactly 30/60 daybreak speaker colours are BELOW the required 4.5:1, measured 4.00-4.42:1 — LUM-0180 re-derives the palette', () => {
    const rows = measure();
    const failing = rows.filter((r) => r.ratio < 4.5);

    // 1. Nothing NEW may drop below AA.
    const added = failing
      .filter((r) => !KNOWN_BELOW_AA.has(r.name))
      .map((r) => `${r.name} rgb(${r.rgb.join(' ')}) = ${r.ratio.toFixed(2)}:1`);
    expect(added, 'new sub-AA daybreak speaker colour(s)').toEqual([]);

    // 2. The debt may shrink, never grow.
    expect(failing.length).toBeLessThanOrEqual(KNOWN_BELOW_AA.size);

    // 3. The worst case may improve, never regress.
    const worst = Math.min(...rows.map((r) => r.ratio));
    expect(worst).toBeGreaterThanOrEqual(RECORDED_WORST - 0.01);
  });
});

// The guard above covered daybreak ONLY, and that gap is why the dark themes kept a
// palette in which 13/30 speaker NAMES and 3/30 body-text colours failed AA — the
// worst at 2.10:1, below even the 3:1 non-text floor (LUM-0164 / W28).
//
// Dark themes are harder to guard than daybreak because the text does not sit on
// `--lumen-bg-deep`: it sits on bg-deep + up to three radial aura layers + the
// canvas fill + the glass fill + two sheen gradients. DARK_WORST_BG below is that
// stack composited at its brightest point under the ALL-THREE-AURAS-OVERLAPPING
// convention (aurora, both sheens on) — aurora's cyan/blue auras make it the
// binding theme of the three. Exact composite rgb(42.92 63.01 82.44), luminance
// 0.04684, rounded up here to 0.04805. Recompute with `scratchpad/w29-core.mjs`
// if the aura or glass tokens change.
//
// W42 CORRECTION (2026-07-29): this block used to claim the constant "can only
// ever be stricter than reality, never more lenient". That is not true as a
// blanket statement, and the rounding-up is not what makes it hold. Measured
// against the REACHABLE brightest point of each shipped dark surface (401x401
// sample of the real gradient geometry, mult=1):
//   aurora .glass card        Y=0.03735  -> constant is stricter  ✅
//   aurora .app-canvas        Y=0.01751  -> constant is stricter  ✅
//   aurora Pulse (auras only) Y=0.01922  -> constant is stricter  ✅
//   aurora .glass-strong      Y=0.05074  -> constant is LENIENT   ⚠️
// The transcript card is plain `glass` (LiveTranscript.tsx:1088), so the guard is
// conservative for every surface that carries speaker text today. It would stop
// being conservative if speaker-coloured text moved onto `.glass-strong` — where
// 11/60 slots measure 4.44:1. Re-derive before any such move.
//
// This guard is real, not decorative: replaying the pre-repair palette
// (git HEAD cb3637d) against this same constant yields 15/60 tokens below 4.5:1,
// worst 2.07:1 (`--lumen-speaker-label-20` = rgb(101 82 244)) — `failures` would
// be non-empty and the assertion would fail.
// W46 NOTE — this guard still asserts against a hand-copied constant, which is
// the same construction that made the daybreak guard lenient. Its comment above
// already concedes the constant is LENIENT for `.glass-strong` (11/60 at
// 4.44:1). It is left alone here only because the surface that binds it is a
// MAIN-window surface, and compositing those is outside this pass; the
// `pulseExtremes` helper above is the pattern to port it to. Tracked in
// LUM-0180 §Non-goals.
describe('dark-theme speaker-colour contrast (WCAG AA)', () => {
  const DARK_WORST_BG = [43, 64, 83] as const;

  it.each(['midnight', 'eclipse', 'aurora'])(
    '%s: every speaker text colour (label + line) meets AA (>= 4.5:1) on the composited backdrop',
    (theme) => {
      const here = dirname(fileURLToPath(import.meta.url));
      const css = readFileSync(resolve(here, 'themes.css'), 'utf8');
      const block = css.split(`:root[data-theme="${theme}"] {`)[1]?.split('\n}')[0] ?? '';
      const re = /--lumen-speaker-(label|line)-(\d+):\s*rgb\((\d+)\s+(\d+)\s+(\d+)\)/g;
      const failures: string[] = [];
      let n = 0;
      for (let m = re.exec(block); m; m = re.exec(block)) {
        n += 1;
        const rgb = [Number(m[3]), Number(m[4]), Number(m[5])];
        const ratio = contrast(rgb, DARK_WORST_BG);
        if (ratio < 4.5)
          failures.push(`${m[1]}-${m[2]} rgb(${rgb.join(' ')}) = ${ratio.toFixed(2)}:1`);
      }
      expect(n).toBe(60); // both 30-colour families parsed, nothing missed
      expect(failures).toEqual([]);
    }
  );
});
