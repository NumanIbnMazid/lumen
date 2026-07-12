/** App + OS theme keys persisted in Settings. */
export type ThemeKey = 'system' | 'midnight' | 'eclipse' | 'daybreak' | 'aurora';

/** Resolved token bundle written to `<html data-theme="…">`. */
export type ResolvedTheme = 'midnight' | 'eclipse' | 'daybreak' | 'aurora';

/** Liquid-glass material intensity (LUM-0034 configurable appearance).
 * "off" is the accessibility rung: opaque panels, no blur. */
export type GlassLevel = 'off' | 'subtle' | 'standard' | 'prominent';

/** Accent palette presets — each overrides the `--lumen-accent-*` triple. */
export type AccentKey = 'iris' | 'horizon' | 'ember' | 'meadow' | 'mono';

export const GLASS_LEVELS: readonly GlassLevel[] = ['off', 'subtle', 'standard', 'prominent'];
export const ACCENT_KEYS: readonly AccentKey[] = ['iris', 'horizon', 'ember', 'meadow', 'mono'];

/** Everything the appearance system needs to paint one webview. */
export interface Appearance {
  theme: ThemeKey;
  glassLevel: GlassLevel;
  /** 0 (solid) … 100 (clearest); 50 keeps the theme's authored look. */
  panelTransparency: number;
  accent: AccentKey;
}

export const DEFAULT_APPEARANCE: Appearance = {
  theme: 'system',
  glassLevel: 'standard',
  panelTransparency: 50,
  accent: 'iris',
};

export function resolvedThemeKey(theme: ThemeKey): ResolvedTheme {
  if (theme !== 'system') return theme;
  return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'midnight' : 'daybreak';
}

export function isGlassLevel(raw: unknown): raw is GlassLevel {
  return typeof raw === 'string' && (GLASS_LEVELS as readonly string[]).includes(raw);
}

export function isAccentKey(raw: unknown): raw is AccentKey {
  return typeof raw === 'string' && (ACCENT_KEYS as readonly string[]).includes(raw);
}

/** Clamp a persisted transparency value into the 0-100 slider range. */
export function clampTransparency(raw: unknown): number {
  const n = typeof raw === 'number' && Number.isFinite(raw) ? raw : 50;
  return Math.min(100, Math.max(0, Math.round(n)));
}

/**
 * Transparency slider → glass-fill alpha multiplier.
 * 50 (default) = 1.0 → today's authored look, unchanged.
 * 0 (solid)    = 1.8 → panels read near-opaque (frosted, Apple beta-3 lesson).
 * 100 (clear)  = 0.35 → clearest allowed; never fully invisible so text keeps
 * a tint film beneath it (WCAG contrast over unknown backdrops).
 */
export function transparencyToAlphaMult(transparency: number): number {
  const t = clampTransparency(transparency);
  if (t <= 50) return 1 + ((50 - t) / 50) * 0.8;
  return 1 - ((t - 50) / 50) * 0.65;
}

/**
 * `theme-boot.js` paints an *inline* background on `<html>` + `<body>` before the
 * bundle loads (FOUC guard for extra webviews), keyed to the OS scheme. That
 * inline style then wins over the theme-reactive CSS (`body { background:
 * var(--lumen-bg-deep) }` + the `html[data-theme] body` rules), so an in-app
 * theme switch (e.g. a dark theme → Daybreak) left the gutter behind the floating
 * panels stuck on the boot colour — translucent panels read dark on a light
 * canvas. Once the bundle is live the CSS is loaded, so we drop the boot inline
 * background and let those theme-reactive rules govern — they follow every switch,
 * including the live-preview path that sets `data-theme` directly.
 */
function syncRootBackground(el: HTMLElement): void {
  el.style.removeProperty('background-color');
  document.body?.style.removeProperty('background-color');
}

/** Set CSS theme tokens on `<html>` — call before first paint (extra webviews, bootstrap). */
export function applyDocumentTheme(theme: ThemeKey): void {
  if (typeof document === 'undefined') return;
  const el = document.documentElement;
  el.setAttribute('data-theme', resolvedThemeKey(theme));
  syncRootBackground(el);
}

/**
 * Apply the full appearance bundle to `<html>`: theme token block, glass
 * material level, accent preset, and the transparency multiplier. One writer
 * for every webview (Main, Pulse, overlay) so they can never disagree.
 */
export function applyDocumentAppearance(appearance: Appearance): void {
  if (typeof document === 'undefined') return;
  const el = document.documentElement;
  el.setAttribute('data-theme', resolvedThemeKey(appearance.theme));
  el.setAttribute('data-glass', appearance.glassLevel);
  el.setAttribute('data-accent', appearance.accent);
  el.style.setProperty(
    '--lumen-glass-alpha-mult',
    transparencyToAlphaMult(appearance.panelTransparency).toFixed(3)
  );
  syncRootBackground(el);
}
