import { useMemo } from 'react';
import type { ThemeKey } from '../hooks/useTheme.js';

interface ThemeTile {
  key: ThemeKey;
  label: string;
  bg: string;
  glass: string;
  accent: string;
}

const THEMES: ThemeTile[] = [
  {
    key: 'system',
    label: 'Auto',
    bg: 'linear-gradient(135deg, #07070b 50%, #f7f5f0 50%)',
    glass: 'rgba(255,255,255,0.08)',
    accent: 'linear-gradient(to right, #818cf8, #d946ef)',
  },
  {
    key: 'midnight',
    label: 'Midnight',
    bg: '#07070b',
    glass: 'rgba(255,255,255,0.06)',
    accent: 'linear-gradient(to right, #818cf8, #d946ef)',
  },
  {
    key: 'eclipse',
    label: 'Eclipse',
    bg: '#000000',
    glass: 'rgba(255,255,255,0.08)',
    accent: 'linear-gradient(to right, #818cf8, #d946ef)',
  },
  {
    key: 'daybreak',
    label: 'Daybreak',
    bg: '#f7f5f0',
    glass: 'rgba(255,255,255,0.70)',
    accent: 'linear-gradient(to right, #6366f1, #c026d3)',
  },
  {
    key: 'aurora',
    label: 'Aurora',
    bg: '#050b14',
    glass: 'rgba(186,230,253,0.08)',
    accent: 'linear-gradient(to right, #22d3ee, #818cf8)',
  },
];

interface Props {
  value: ThemeKey;
  onChange: (theme: ThemeKey) => void;
  onPreviewStart?: (theme: ThemeKey) => void;
  onPreviewEnd?: () => void;
}

export function ThemePicker({ value, onChange, onPreviewStart, onPreviewEnd }: Props) {
  const selectedIndex = useMemo(
    () =>
      Math.max(
        0,
        THEMES.findIndex((tile) => tile.key === value)
      ),
    [value]
  );

  return (
    <div
      role="radiogroup"
      aria-label="Theme"
      className="flex flex-wrap gap-3"
      onKeyDown={(e) => {
        if (!['ArrowRight', 'ArrowLeft', 'ArrowDown', 'ArrowUp'].includes(e.key)) return;
        e.preventDefault();
        const delta = e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : -1;
        const nextIndex = (selectedIndex + delta + THEMES.length) % THEMES.length;
        const next = THEMES[nextIndex];
        if (!next) return;
        onChange(next.key);
      }}
    >
      {THEMES.map((tile, idx) => {
        const selected = value === tile.key;
        return (
          <button
            key={tile.key}
            type="button"
            // biome-ignore lint/a11y/useSemanticElements: visual tile radio group; button+role="radio" is correct for custom-styled controls
            role="radio"
            aria-checked={selected}
            onClick={() => onChange(tile.key)}
            onMouseEnter={() => onPreviewStart?.(tile.key)}
            onMouseLeave={() => onPreviewEnd?.()}
            className={[
              'relative flex flex-col items-center gap-1.5 rounded-xl p-1.5 transition-all focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[color-mix(in_srgb,var(--lumen-accent-from)_60%,transparent)]',
              selected
                ? 'ring-2 ring-[color-mix(in_srgb,var(--lumen-accent-from)_70%,transparent)] ring-offset-2 ring-offset-transparent'
                : 'ring-1 ring-[var(--lumen-glass-border)] hover:ring-[var(--lumen-glass-border-strong)]',
            ].join(' ')}
            tabIndex={selected ? 0 : -1}
            onFocus={() => onPreviewStart?.(tile.key)}
            onBlur={() => onPreviewEnd?.()}
            aria-posinset={idx + 1}
            aria-setsize={THEMES.length}
          >
            {/* Mini preview */}
            <div className="h-12 w-20 overflow-hidden rounded-lg" style={{ background: tile.bg }}>
              {/* Aura blobs */}
              <div className="relative h-full w-full">
                <div
                  className="absolute left-1 top-0 h-6 w-6 rounded-full blur-md"
                  style={{ background: 'rgba(99,102,241,0.4)' }}
                />
                {/* Glass card */}
                <div
                  className="absolute bottom-1 left-1/2 -translate-x-1/2 h-5 w-14 rounded-md border border-white/10"
                  style={{ background: tile.glass, backdropFilter: 'blur(8px)' }}
                />
                {/* Accent strip */}
                <div
                  className="absolute bottom-2 left-1/2 -translate-x-1/2 h-0.5 w-8 rounded-full"
                  style={{ background: tile.accent }}
                />
              </div>
            </div>
            <span
              className="text-[11px] font-medium"
              style={{ color: 'var(--lumen-text-secondary)' }}
            >
              {tile.label}
            </span>
          </button>
        );
      })}
    </div>
  );
}
