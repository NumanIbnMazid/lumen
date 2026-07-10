/**
 * Shared UI primitive kit (LUM-0034 full redesign).
 *
 * One place that encodes the Liquid Glass design language — page headers,
 * glass cards, sections, segmented controls, pills, empty states, stat tiles.
 * Every surface adopts these so the app reads as one system instead of a
 * dozen ad-hoc inline-styled screens. All colours come from `--lumen-*`
 * tokens, so themes + the configurable glass/accent settings flow through
 * automatically. Nothing here does I/O — pure presentation, test-friendly.
 */

import type { ButtonHTMLAttributes, ReactNode } from 'react';

// ── PageHeader ──────────────────────────────────────────────────────────────

/**
 * Consistent surface header: optional eyebrow, a display-scale title, an
 * optional subtitle, and a right-aligned actions slot. Replaces the scattered
 * `<h1 className="text-2xl font-bold tracking-tight">` across pages.
 */
export function PageHeader({
  title,
  subtitle,
  eyebrow,
  actions,
  icon,
}: {
  title: ReactNode;
  subtitle?: ReactNode;
  eyebrow?: ReactNode;
  actions?: ReactNode;
  icon?: ReactNode;
}) {
  return (
    <div className="flex flex-wrap items-start justify-between gap-4">
      <div className="flex min-w-0 items-center gap-3.5">
        {icon ? (
          <div
            className="flex h-11 w-11 shrink-0 items-center justify-center rounded-2xl text-white"
            style={{
              background:
                'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
              boxShadow: '0 14px 30px -14px var(--lumen-accent-glow)',
            }}
          >
            {icon}
          </div>
        ) : null}
        <div className="min-w-0">
          {eyebrow ? <p className="lumen-eyebrow mb-1">{eyebrow}</p> : null}
          <h1
            className="lumen-display text-2xl leading-tight"
            style={{ color: 'var(--lumen-text-primary)' }}
          >
            {title}
          </h1>
          {subtitle ? (
            <p className="mt-1 text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
              {subtitle}
            </p>
          ) : null}
        </div>
      </div>
      {actions ? <div className="flex shrink-0 items-center gap-2">{actions}</div> : null}
    </div>
  );
}

// ── GlassCard ───────────────────────────────────────────────────────────────

/**
 * The canonical rounded glass surface. `strong` uses the heavier material
 * (`glass-strong`); `interactive` adds the hover wash + a subtle lift for
 * clickable cards (no layout shift — transform only). Polymorphic between a
 * div and a button via `onClick`.
 */
export function GlassCard({
  children,
  strong,
  interactive,
  onClick,
  className = '',
  ariaLabel,
}: {
  children: ReactNode;
  strong?: boolean;
  interactive?: boolean;
  onClick?: () => void;
  className?: string;
  ariaLabel?: string;
}) {
  const base = [
    strong ? 'glass-strong' : 'glass',
    'rounded-2xl',
    interactive ? 'lumen-card-interactive lumen-interactive-hover text-left' : '',
    className,
  ]
    .filter(Boolean)
    .join(' ');

  if (onClick || interactive) {
    return (
      <button type="button" onClick={onClick} aria-label={ariaLabel} className={`${base} w-full`}>
        {children}
      </button>
    );
  }
  return <div className={base}>{children}</div>;
}

// ── Section ─────────────────────────────────────────────────────────────────

/** A titled content block: eyebrow-style title, optional description + actions. */
export function Section({
  title,
  description,
  actions,
  children,
}: {
  title?: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="space-y-4">
      {title || actions ? (
        <div className="flex items-end justify-between gap-3">
          <div>
            {title ? (
              <h2
                className="text-sm font-semibold tracking-tight"
                style={{ color: 'var(--lumen-text-primary)' }}
              >
                {title}
              </h2>
            ) : null}
            {description ? (
              <p className="mt-1 text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
                {description}
              </p>
            ) : null}
          </div>
          {actions ? <div className="flex shrink-0 items-center gap-2">{actions}</div> : null}
        </div>
      ) : null}
      {children}
    </section>
  );
}

// ── Segmented control ────────────────────────────────────────────────────────

export interface SegmentedOption<T extends string> {
  value: T;
  label: ReactNode;
  hint?: string;
}

/** Accessible glass segmented control (radiogroup) — themes/accent aware. */
export function Segmented<T extends string>({
  options,
  value,
  onChange,
  ariaLabel,
}: {
  options: SegmentedOption<T>[];
  value: T;
  onChange: (value: T) => void;
  ariaLabel: string;
}) {
  return (
    <div role="radiogroup" aria-label={ariaLabel} className="flex flex-wrap gap-2">
      {options.map((opt) => {
        const selected = opt.value === value;
        return (
          <button
            key={opt.value}
            type="button"
            // biome-ignore lint/a11y/useSemanticElements: segmented control, custom-styled radio
            role="radio"
            aria-checked={selected}
            title={opt.hint}
            onClick={() => onChange(opt.value)}
            className="rounded-xl border px-3.5 py-2 text-sm font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[color-mix(in_srgb,var(--lumen-accent-from)_55%,transparent)]"
            style={
              selected
                ? {
                    color: 'var(--lumen-text-primary)',
                    borderColor: 'color-mix(in srgb, var(--lumen-accent-from) 55%, transparent)',
                    backgroundColor: 'var(--lumen-hover-surface)',
                  }
                : { color: 'var(--lumen-text-secondary)', borderColor: 'var(--lumen-glass-border)' }
            }
          >
            {opt.label}
          </button>
        );
      })}
    </div>
  );
}

// ── Pill ─────────────────────────────────────────────────────────────────────

export type PillTone = 'live' | 'warn' | 'success' | 'info' | 'neutral';

/** Status pill wrapping the theme-safe `.lumen-pill-*` utilities. */
export function Pill({
  tone = 'neutral',
  children,
  className = '',
}: {
  tone?: PillTone;
  children: ReactNode;
  className?: string;
}) {
  return <span className={`lumen-pill lumen-pill-${tone} ${className}`}>{children}</span>;
}

// ── EmptyState ───────────────────────────────────────────────────────────────

/** The recurring "nothing here yet" card — never a dead end; carries a CTA. */
export function EmptyState({
  icon,
  title,
  description,
  action,
}: {
  icon?: ReactNode;
  title: ReactNode;
  description?: ReactNode;
  action?: ReactNode;
}) {
  return (
    <GlassCard>
      <div className="flex flex-col items-center gap-3 px-6 py-10 text-center">
        {icon ? (
          <div
            className="flex h-11 w-11 items-center justify-center rounded-2xl"
            style={{
              background: 'var(--lumen-glass-fill-strong)',
              color: 'var(--lumen-text-tertiary)',
            }}
          >
            {icon}
          </div>
        ) : null}
        <div className="space-y-1">
          <p className="text-sm font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
            {title}
          </p>
          {description ? (
            <p
              className="mx-auto max-w-sm text-xs leading-relaxed"
              style={{ color: 'var(--lumen-text-secondary)' }}
            >
              {description}
            </p>
          ) : null}
        </div>
        {action ? <div className="mt-1">{action}</div> : null}
      </div>
    </GlassCard>
  );
}

// ── Stat tile ────────────────────────────────────────────────────────────────

/** Compact label/value tile (tabular value, no layout shift on change). */
export function Stat({ label, value }: { label: ReactNode; value: ReactNode }) {
  return (
    <div className="rounded-xl px-3 py-2" style={{ background: 'var(--lumen-glass-fill-strong)' }}>
      <p
        className="text-[10px] uppercase tracking-wide"
        style={{ color: 'var(--lumen-text-tertiary)' }}
      >
        {label}
      </p>
      <p
        className="lumen-tabular-nums mt-0.5 text-sm font-semibold"
        style={{ color: 'var(--lumen-text-primary)' }}
      >
        {value}
      </p>
    </div>
  );
}

// ── Buttons ──────────────────────────────────────────────────────────────────

type ButtonVariant = 'primary' | 'secondary' | 'ghost' | 'danger';

/** The one button. `primary` is the single accent-gradient CTA per surface. */
export function Button({
  variant = 'secondary',
  children,
  className = '',
  ...rest
}: { variant?: ButtonVariant } & ButtonHTMLAttributes<HTMLButtonElement>) {
  const base =
    'inline-flex items-center justify-center gap-2 rounded-xl px-4 py-2.5 text-sm font-semibold transition-all focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[color-mix(in_srgb,var(--lumen-accent-from)_55%,transparent)] disabled:opacity-50 disabled:cursor-not-allowed';
  if (variant === 'primary') {
    return (
      <button
        {...rest}
        className={`${base} text-white lumen-btn-primary ${className}`}
        style={{
          background:
            'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
          boxShadow: '0 10px 24px -12px var(--lumen-accent-glow)',
        }}
      >
        {children}
      </button>
    );
  }
  if (variant === 'danger') {
    return (
      <button
        {...rest}
        className={`${base} lumen-danger-hover ${className}`}
        style={{
          color: 'var(--lumen-status-live-text)',
          border: '1px solid var(--lumen-glass-border)',
        }}
      >
        {children}
      </button>
    );
  }
  const ghost = variant === 'ghost';
  return (
    <button
      {...rest}
      className={`${base} lumen-interactive-hover ${className}`}
      style={{
        color: 'var(--lumen-text-primary)',
        border: ghost ? '1px solid transparent' : '1px solid var(--lumen-glass-border)',
        backgroundColor: ghost ? 'transparent' : 'var(--lumen-glass-fill)',
      }}
    >
      {children}
    </button>
  );
}
