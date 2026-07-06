import { languageLabel } from '../lib/transcriptionLanguageOptions.js';

/**
 * Compact language indicator for a meeting (LUM-0034 phase D / LUM-0051). Shows
 * the effective spoken language: a manual pick renders that language; `auto`
 * renders "Auto" until detection resolves, then "Auto · <detected>" (the
 * Fireflies/deep-dive requirement to surface the detected language). Read-only
 * display — the picker lives in the capture controls / Settings.
 */
export function LanguageChip({
  selected,
  detected,
}: {
  selected: string;
  detected?: string | null;
}) {
  const isAuto = (selected ?? 'auto').toLowerCase() === 'auto';
  const label =
    isAuto && detected
      ? `Auto · ${languageLabel(detected)}`
      : isAuto
        ? 'Auto'
        : languageLabel(selected);
  return (
    <span
      className="inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-xs font-medium"
      style={{
        borderColor: 'var(--lumen-glass-border)',
        color: 'var(--lumen-text-secondary)',
        backgroundColor: 'var(--lumen-input-fill)',
      }}
      title={isAuto && detected ? `Auto-detected: ${languageLabel(detected)}` : undefined}
    >
      <svg viewBox="0 0 20 20" fill="currentColor" className="h-3 w-3" aria-hidden="true">
        <path
          fillRule="evenodd"
          d="M10 2a8 8 0 100 16 8 8 0 000-16zM4.5 7h2.3c.2-1 .5-1.9.9-2.6A6.03 6.03 0 004.5 7zm-.4 3a6 6 0 010-2h2.5a13 13 0 000 2H4.1zm.4 3a6.03 6.03 0 003.2 2.6c-.4-.7-.7-1.6-.9-2.6H4.5zm4.1 0c.3 1.3.8 2.2 1.4 2.6.6-.4 1-1.3 1.4-2.6H8.6zm.2-3a11 11 0 010-2h2.4a11 11 0 010 2H8.8zm4.9 0a13 13 0 000-2h2.5a6 6 0 010 2h-2.5zm-.3-3c-.2-1-.5-1.9-.9-2.6A6.03 6.03 0 0115.5 7h-2.3zm-1.7 0c-.4-1.3-.9-2.2-1.4-2.6-.6.4-1.1 1.3-1.4 2.6h2.8zm1.7 6h2.3a6.03 6.03 0 01-3.2 2.6c.4-.7.7-1.6.9-2.6z"
          clipRule="evenodd"
        />
      </svg>
      {label}
    </span>
  );
}
