// Design tokens for Lumen's glass aesthetic.
// Per spec §3.10 R-10.5: glassmorphism / Apple Liquid Glass look.
// Applied via Tailwind CSS variables — see apps/desktop/src/index.css.

export const glass = {
  background: 'color-mix(in srgb, var(--surface) 60%, transparent)',
  backdropFilter: 'blur(20px) saturate(180%)',
  webkitBackdropFilter: 'blur(20px) saturate(180%)',
  border: '1px solid color-mix(in srgb, var(--border) 50%, transparent)',
} as const;

export const accentColors = {
  sky: '#0EA5E9',
  violet: '#8B5CF6',
  emerald: '#10B981',
  rose: '#F43F5E',
  amber: '#F59E0B',
  teal: '#14B8A6',
  indigo: '#6366F1',
  orange: '#F97316',
} as const satisfies Record<string, string>;

export type AccentColor = keyof typeof accentColors;

export const defaultAccent: AccentColor = 'sky';
