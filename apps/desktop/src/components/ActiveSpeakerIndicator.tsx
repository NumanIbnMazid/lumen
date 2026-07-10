import type { CSSProperties } from 'react';
import type { SpeakerMatchStatus } from '../lib/speakerDisplay.js';
import { matchStatusColorVar, matchStatusLabel } from '../lib/speakerDisplay.js';
import { SpeakerAvatar } from './SpeakerAvatar.js';

export interface ActiveSpeakerIndicatorProps {
  /** Display name or "Speaker N". */
  name: string;
  /** Acoustic identity state (LUM-0055 confidence gate → auto/manual/unknown). */
  status: SpeakerMatchStatus;
  /** True while this person is currently talking — drives the ambient pulse. */
  speaking?: boolean;
  /** Diarization cluster id — when given with `order`, shows a colour avatar. */
  speakerId?: string | null;
  /** Stable speaker order for the avatar colour + numbering. */
  order?: string[];
  className?: string;
}

/**
 * Live "who is speaking now" chip — the visible payoff of the acoustic speaker
 * engine (LUM-0068 speaker-aware segmentation → clean per-turn identity). Shows
 * the current speaker with a token-coloured identity dot (Recognised / Confirmed
 * / Unidentified — the SAME vocabulary as {@link matchStatusLabel} and the
 * Speaker Studio legend), an ambient speaking pulse, and the plain-language
 * state. Announces via `aria-live` so screen readers track the active speaker.
 *
 * Pure presentational — no hooks, no Tauri — so it renders in tests and can be
 * wired above the Live Meeting transcript (LUM-0034 phase F) without a rewrite.
 */
export function ActiveSpeakerIndicator({
  name,
  status,
  speaking = false,
  speakerId = null,
  order,
  className = '',
}: ActiveSpeakerIndicatorProps) {
  const color = matchStatusColorVar(status);
  // Colour avatar when we have speaker order (Live Meeting); otherwise a token
  // identity dot. Either leads the chip and pulses while the person is talking.
  const leading = order ? (
    <span
      className={['inline-flex rounded-full', speaking ? 'lumen-avatar-speaking' : '']
        .join(' ')
        .trim()}
    >
      <SpeakerAvatar name={name} speakerId={speakerId} order={order} size={22} />
    </span>
  ) : (
    <span
      className={['lumen-speaking-dot', speaking ? 'lumen-speaking-dot--live' : '']
        .join(' ')
        .trim()}
      style={{ '--dot': color } as CSSProperties}
      aria-hidden="true"
    />
  );
  return (
    // <output> carries an implicit role="status" + aria-live="polite" (semantic
    // element preferred over role="status" — biome useSemanticElements).
    <output
      className={[
        'lumen-active-speaker glass inline-flex items-center gap-2.5 rounded-full px-3 py-1.5',
        className,
      ]
        .join(' ')
        .trim()}
      aria-live="polite"
      aria-label={`Speaking: ${name} — ${matchStatusLabel(status)}`}
    >
      {leading}
      <span className="truncate text-sm font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
        {name}
      </span>
      <span className="text-[11px] font-medium" style={{ color }}>
        {matchStatusLabel(status)}
      </span>
    </output>
  );
}
