import { useId } from 'react';
import {
  type AccentKey,
  type GlassLevel,
  clampTransparency,
  transparencyToAlphaMult,
} from '../lib/documentTheme.js';

/**
 * Configurable Liquid-Glass appearance controls (LUM-0034): material
 * intensity, panel transparency, and accent preset. Rendered under the
 * ThemePicker in Settings → Appearance. Every control previews live by
 * writing the same attributes/vars ThemeProvider owns; persistence happens
 * through the normal settings save (the caller's `onChange`).
 *
 * Ladder honesty: "Off" is the accessibility rung — opaque panels, zero blur
 * (mirrors macOS Reduce Transparency). The OS-level preference always wins
 * via media queries in themes.css, whatever is picked here.
 */

const GLASS_OPTIONS: { key: GlassLevel; label: string; hint: string }[] = [
  { key: 'off', label: 'Off', hint: 'Solid panels, no blur — maximum legibility' },
  { key: 'subtle', label: 'Subtle', hint: 'A hint of frost' },
  { key: 'standard', label: 'Standard', hint: 'The signature Lumen glass' },
  { key: 'prominent', label: 'Prominent', hint: 'Deep frost, maximum depth' },
];

const ACCENT_OPTIONS: { key: AccentKey; label: string; from: string; to: string }[] = [
  { key: 'iris', label: 'Iris', from: '#818cf8', to: '#d946ef' },
  { key: 'horizon', label: 'Horizon', from: '#38bdf8', to: '#6366f1' },
  { key: 'ember', label: 'Ember', from: '#fb923c', to: '#e11d48' },
  { key: 'meadow', label: 'Meadow', from: '#34d399', to: '#0ea5e9' },
  { key: 'mono', label: 'Mono', from: '#d4d4d8', to: '#71717a' },
];

export function GlassLevelControl({
  value,
  onChange,
}: {
  value: GlassLevel;
  onChange: (level: GlassLevel) => void;
}) {
  return (
    <div role="radiogroup" aria-label="Glass effect" className="flex flex-wrap gap-2">
      {GLASS_OPTIONS.map((opt) => {
        const selected = value === opt.key;
        return (
          <button
            key={opt.key}
            type="button"
            // biome-ignore lint/a11y/useSemanticElements: segmented control; button+role="radio" matches ThemePicker's pattern
            role="radio"
            aria-checked={selected}
            title={opt.hint}
            onClick={() => {
              onChange(opt.key);
              document.documentElement.setAttribute('data-glass', opt.key);
            }}
            className={[
              'rounded-xl border px-3.5 py-2 text-sm font-medium transition-colors',
              'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[color-mix(in_srgb,var(--lumen-accent-from)_55%,transparent)]',
            ].join(' ')}
            style={
              selected
                ? {
                    color: 'var(--lumen-text-primary)',
                    borderColor: 'color-mix(in srgb, var(--lumen-accent-from) 55%, transparent)',
                    backgroundColor: 'var(--lumen-hover-surface)',
                  }
                : {
                    color: 'var(--lumen-text-secondary)',
                    borderColor: 'var(--lumen-glass-border)',
                  }
            }
          >
            {opt.label}
          </button>
        );
      })}
    </div>
  );
}

export function TransparencySlider({
  value,
  disabled,
  onChange,
}: {
  value: number;
  /** The slider is inert while the glass level is "off" (panels are opaque). */
  disabled?: boolean;
  onChange: (transparency: number) => void;
}) {
  const id = useId();
  const t = clampTransparency(value);
  return (
    <div className={disabled ? 'opacity-50' : ''}>
      <div className="flex items-center justify-between">
        <label
          htmlFor={id}
          className="text-xs font-medium"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          Panel transparency
        </label>
        <span
          className="lumen-tabular-nums text-xs"
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          {t}
        </span>
      </div>
      <input
        id={id}
        type="range"
        min={0}
        max={100}
        step={5}
        value={t}
        disabled={disabled}
        onChange={(e) => {
          const next = clampTransparency(Number(e.target.value));
          onChange(next);
          document.documentElement.style.setProperty(
            '--lumen-glass-alpha-mult',
            transparencyToAlphaMult(next).toFixed(3)
          );
        }}
        className="mt-1.5 w-full accent-[var(--lumen-accent-from)]"
        aria-label="Panel transparency"
      />
      <div
        className="flex justify-between text-[10px]"
        style={{ color: 'var(--lumen-text-muted)' }}
      >
        <span>Solid</span>
        <span>Clear</span>
      </div>
    </div>
  );
}

export function AccentPicker({
  value,
  onChange,
}: {
  value: AccentKey;
  onChange: (accent: AccentKey) => void;
}) {
  return (
    <div role="radiogroup" aria-label="Accent color" className="flex flex-wrap gap-2.5">
      {ACCENT_OPTIONS.map((opt) => {
        const selected = value === opt.key;
        return (
          <button
            key={opt.key}
            type="button"
            // biome-ignore lint/a11y/useSemanticElements: swatch radio group, same pattern as ThemePicker
            role="radio"
            aria-checked={selected}
            title={opt.label}
            onClick={() => {
              onChange(opt.key);
              document.documentElement.setAttribute('data-accent', opt.key);
            }}
            className={[
              'flex flex-col items-center gap-1 rounded-xl p-1.5 transition-all focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[color-mix(in_srgb,var(--lumen-accent-from)_55%,transparent)]',
              selected
                ? 'ring-2 ring-[color-mix(in_srgb,var(--lumen-accent-from)_70%,transparent)]'
                : 'ring-1 ring-transparent hover:ring-[var(--lumen-glass-border-strong)]',
            ].join(' ')}
          >
            <span
              aria-hidden="true"
              className="h-7 w-7 rounded-full border"
              style={{
                background: `linear-gradient(135deg, ${opt.from}, ${opt.to})`,
                borderColor: 'var(--lumen-glass-border-strong)',
              }}
            />
            <span className="text-[10px]" style={{ color: 'var(--lumen-text-secondary)' }}>
              {opt.label}
            </span>
          </button>
        );
      })}
    </div>
  );
}
