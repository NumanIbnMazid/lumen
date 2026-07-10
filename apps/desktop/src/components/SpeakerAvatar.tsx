import type { CSSProperties } from 'react';
import {
  type SpeakerMatchStatus,
  matchStatusColorVar,
  matchStatusLabel,
} from '../lib/speakerDisplay.js';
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
  /**
   * Optional acoustic-identity state (LUM-0034 Live-Meeting elevation). When
   * set, a small corner dot surfaces Recognised / Confirmed / Unidentified
   * inline — the same vocabulary as {@link SpeakerIdentityLegend} — so the
   * on-device identity engine's confidence is visible right on the transcript,
   * not only in Speaker Studio. Omit to render a plain avatar (no dot).
   */
  status?: SpeakerMatchStatus;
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
  status,
}: SpeakerAvatarProps) {
  const chrome: SpeakerChrome = speakerColor(speakerId, order);
  const color =
    typeof chrome.labelStyle.color === 'string'
      ? chrome.labelStyle.color
      : 'var(--lumen-text-secondary)';
  const avatar = (
    <span
      className={[
        'lumen-speaker-avatar inline-flex items-center justify-center rounded-full',
        status ? '' : className,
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

  if (!status) return avatar;

  // Corner identity dot: ~30% of the avatar, min 6px, ringed in the surface
  // colour so it reads on any background. `title` gives hover context; the
  // chip's own status pill/text carries the label for screen readers.
  const dot = Math.max(6, Math.round(size * 0.3));
  return (
    <span
      className={['lumen-speaker-avatar-wrap relative inline-flex', className].join(' ').trim()}
      title={matchStatusLabel(status)}
      data-identity-status={status}
    >
      {avatar}
      <span
        aria-hidden="true"
        className="absolute rounded-full"
        style={
          {
            width: dot,
            height: dot,
            right: -1,
            bottom: -1,
            backgroundColor: matchStatusColorVar(status),
            boxShadow: '0 0 0 1.5px var(--lumen-bg-deep)',
          } as CSSProperties
        }
      />
    </span>
  );
}
