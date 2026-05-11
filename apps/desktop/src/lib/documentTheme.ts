/** App + OS theme keys persisted in Settings. */
export type ThemeKey = 'system' | 'midnight' | 'eclipse' | 'daybreak';

/** Resolved token bundle written to `<html data-theme="…">`. */
export type ResolvedTheme = 'midnight' | 'eclipse' | 'daybreak';

export function resolvedThemeKey(theme: ThemeKey): ResolvedTheme {
  if (theme !== 'system') return theme;
  return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'midnight' : 'daybreak';
}

/** Set CSS theme tokens on `<html>` — call before first paint (extra webviews, bootstrap). */
export function applyDocumentTheme(theme: ThemeKey): void {
  if (typeof document === 'undefined') return;
  document.documentElement.setAttribute('data-theme', resolvedThemeKey(theme));
}
