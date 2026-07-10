import type { CSSProperties } from 'react';
import { type SpeakerChrome, speakerColor } from '../lib/transcript.js';

/**
 * Initials for a speaker avatar: "Speaker 3" → "3"; "Rashid Khan" → "RK";
 * single word → first two letters. Never empty.
 */
export function speakerInitials(name: string): string {
  const trimmed = name.trim();
  if (!trimmed) return '?';
  const numbered = trimmed.match(/^Speaker\s+(\d+)$/i);
  if (numbered?.[1]) return numbered[1];
  const parts = trimmed.split(/\s+/).filter(Boolean);
  if (parts.length === 1) return (parts[0] ?? '').slice(0, 2).toUpperCase();
  return ((parts[0]?.[0] ?? '') + (parts.at(-1)?.[0] ?? '')).toUpperCase();
}

export interface SpeakerAvatarProps {
  name: string;
  /** Diarization cluster id — drives the per-speaker colour (themes.css palette). */
  speakerId: string | null;
  /** Stable speaker order for consistent colour + "Speaker N" numbering. */
  order: string[];
  /** Pixel diameter (default 24). */
  size?: number;
  className?: string;
}

/**
 * Per-speaker colour-coded initials avatar (LUM-0034 / LUM-0068). The competitor
 * teardown showed every rival degrades to flat "Speaker N" text labels; Lumen's
 * stable acoustic identity lets us give each voice a consistent colour + avatar
 * — the category's differentiator. Reuses the `speakerColor` palette so the
 * avatar, transcript line, and speaker strip all agree. Colour lives in the
 * initials + border on a neutral glass chip (no colour-mix — WebView-safe).
 */
export function SpeakerAvatar({
  name,
  speakerId,
  order,
  size = 24,
  className = '',
}: SpeakerAvatarProps) {
  const chrome: SpeakerChrome = speakerColor(speakerId, order);
  const color =
    typeof chrome.labelStyle.color === 'string'
      ? chrome.labelStyle.color
      : 'var(--lumen-text-secondary)';
  return (
    <span
      className={[
        'lumen-speaker-avatar inline-flex items-center justify-center rounded-full',
        className,
      ]
        .join(' ')
        .trim()}
      style={
        {
          width: size,
          height: size,
          fontSize: Math.round(size * 0.42),
          fontWeight: 600,
          color,
          background: 'var(--lumen-glass-fill-strong)',
          border: `1px solid ${color}`,
          lineHeight: 1,
        } as CSSProperties
      }
      aria-hidden="true"
    >
      {speakerInitials(name)}
    </span>
  );
}
