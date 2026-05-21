/** Shared Lumen sunburst mark (sidebar, boot, sign-in). */
export function LumenMark({ size = 'md' }: { size?: 'sm' | 'md' | 'lg' }) {
  const box =
    size === 'sm'
      ? 'h-7 w-7 rounded-lg'
      : size === 'lg'
        ? 'h-14 w-14 rounded-2xl'
        : 'h-10 w-10 rounded-xl';
  const icon = size === 'sm' ? 'h-3.5 w-3.5' : size === 'lg' ? 'h-7 w-7' : 'h-5 w-5';

  return (
    <div
      className={`flex shrink-0 items-center justify-center shadow-md ${box}`}
      style={{
        background: 'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-to))',
        boxShadow: '0 10px 28px -10px var(--lumen-accent-glow)',
      }}
    >
      <svg
        viewBox="0 0 24 24"
        fill="none"
        className={icon}
        style={{ color: 'var(--lumen-on-accent-text, #fff)' }}
        aria-hidden="true"
      >
        <path
          d="M12 3v2m0 14v2m9-9h-2M5 12H3m15.364-6.364l-1.414 1.414M6.05 17.95l-1.414 1.414m0-13.728l1.414 1.414m11.314 11.314l1.414 1.414"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
        />
      </svg>
    </div>
  );
}
