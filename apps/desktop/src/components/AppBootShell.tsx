/** Full-screen startup shell — shown while settings hydrate or before React replaces `#boot-loader`. */
export function AppBootShell() {
  const theme = document.documentElement.dataset.theme;
  const isLight = theme === 'daybreak';

  return (
    <div
      className="relative flex min-h-screen flex-col items-center justify-center overflow-hidden px-6"
      style={{
        background: 'var(--lumen-bg-deep, #07070b)',
        color: 'var(--lumen-text-primary, rgba(255,255,255,0.92))',
      }}
      aria-busy="true"
      aria-label="Loading Lumen"
    >
      <div
        className="pointer-events-none absolute inset-0"
        aria-hidden
        style={{
          background: isLight
            ? 'radial-gradient(ellipse 80% 60% at 50% -10%, var(--lumen-bg-aura-1, rgba(99,102,241,0.12)), transparent 70%), radial-gradient(ellipse 60% 50% at 100% 100%, var(--lumen-bg-aura-2, rgba(168,85,247,0.08)), transparent 65%)'
            : 'radial-gradient(ellipse 80% 60% at 50% -10%, var(--lumen-bg-aura-1, rgba(99,102,241,0.18)), transparent 70%), radial-gradient(ellipse 60% 50% at 100% 100%, var(--lumen-bg-aura-2, rgba(168,85,247,0.12)), transparent 65%)',
        }}
      />

      <div
        className="relative flex flex-col items-center gap-6 rounded-2xl px-10 py-9 text-center"
        style={{
          background: 'var(--lumen-glass-fill-strong, rgba(255,255,255,0.06))',
          border: '1px solid var(--lumen-glass-border-strong, rgba(255,255,255,0.1))',
          boxShadow: 'var(--lumen-glass-shadow-strong, 0 16px 48px -12px rgba(0,0,0,0.6))',
          backdropFilter: 'blur(24px)',
          WebkitBackdropFilter: 'blur(24px)',
        }}
      >
        <div
          className="flex h-14 w-14 items-center justify-center rounded-2xl shadow-lg"
          style={{
            background:
              'linear-gradient(135deg, var(--lumen-accent-from, #818cf8), var(--lumen-accent-to, #d946ef))',
            boxShadow: '0 12px 32px -8px var(--lumen-accent-glow, rgba(99,102,241,0.4))',
          }}
        >
          <svg
            viewBox="0 0 24 24"
            fill="none"
            className="h-7 w-7"
            style={{ color: 'var(--lumen-text-primary, #fff)' }}
            role="img"
            aria-label="Lumen"
          >
            <path
              d="M12 3v2m0 14v2m9-9h-2M5 12H3m15.364-6.364l-1.414 1.414M6.05 17.95l-1.414 1.414m0-13.728l1.414 1.414m11.314 11.314l1.414 1.414"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
            />
          </svg>
        </div>

        <div className="space-y-1.5">
          <p
            className="text-lg font-semibold tracking-tight"
            style={{ color: 'var(--lumen-text-primary)' }}
          >
            Lumen
          </p>
          <p
            className="text-sm"
            style={{ color: 'var(--lumen-text-secondary, rgba(255,255,255,0.6))' }}
          >
            Starting your workspace…
          </p>
        </div>

        <div className="lumen-spinner h-9 w-9 border-2" role="status" aria-label="Loading" />
      </div>
    </div>
  );
}
