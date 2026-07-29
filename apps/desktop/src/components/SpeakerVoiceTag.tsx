import { voiceTagAccessibleLabel } from '../lib/voiceTag.js';

export interface SpeakerVoiceTagProps {
  /** Letter from {@link voiceTagLabel} — keyed on the diarization id, not the name. */
  tag: string;
  /**
   * Row accent. It rings the tag as reinforcement only — the LETTER stays on
   * the neutral primary text colour. Several `--lumen-speaker-label-*` slots
   * land near 3.5:1 on the dark glass surface, which is fine for the 13 px
   * bold speaker name but not for a 9 px glyph that is the whole point of the
   * affordance. Neutral keeps it legible in every theme and accent.
   */
  color: string;
}

/**
 * Marker shown in place of the speaker dot while a live speaker is still
 * unnamed (LUM-0134).
 *
 * Two channels carry the difference: the letter (works with no colour vision at
 * all) and the accent colour (unchanged from before). The dot it replaces was
 * `aria-hidden`, so two consecutive `Unknown speaker` rows were indistinguishable
 * to a screen reader as well — `role="img"` with a name fixes that without
 * touching the speaker NAME, which must stay `Unknown speaker`
 * (LUM-0128/0129: provisional speakers are not presented as identities).
 *
 * Sized to sit inside the meta row's existing `min-height: 1.25rem`, so Pulse's
 * tight `sm` rows do not grow.
 */
export function SpeakerVoiceTag({ tag, color }: SpeakerVoiceTagProps) {
  const label = voiceTagAccessibleLabel(tag);
  return (
    <span
      className="lumen-transcript-voice-tag"
      style={{ borderColor: color }}
      role="img"
      aria-label={label}
      title={`${label} — not identified yet`}
      data-voice-tag={tag}
    >
      {tag}
    </span>
  );
}
