import { voiceTagAccessibleLabel } from '../lib/voiceTag.js';

export interface SpeakerVoiceTagProps {
  /** Letter from {@link voiceTagLabel} — keyed on the diarization id, not the name. */
  tag: string;
  /**
   * Row accent. It rings the tag as reinforcement only — the LETTER stays on
   * the neutral primary text colour, and must stay that way.
   *
   * The rule this comment used to state was wrong, so state it correctly:
   * WCAG large text is 18.66 px bold (14 pt) or 24 px regular (18 pt). The
   * speaker name is 13 px bold (`.lumen-transcript-speaker-name`,
   * index.css), which gets **no** large-text exemption — the 4.5:1 floor
   * applies to it exactly as it does to body copy. The old claim that the
   * palette sat "near 3.5:1" was also wrong: the worst slot measured
   * **2.10:1**, below even the 3:1 non-text floor.
   *
   * That palette has since been re-derived and every slot now clears 4.5:1
   * (LUM-0164). The glyph still stays
   * neutral, because the reason was never the palette's contrast: a 9 px
   * glyph is the smallest ink in the row and the whole affordance depends on
   * reading it, so it takes the primary text colour and lets the ring carry
   * the accent.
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
      // Only the ring takes the speaker's accent; the glyph stays neutral.
      //
      // Painting the letter in the palette colour too was tried on 2026-08-07,
      // to answer a report that a row showed "two different colours". It is
      // wrong twice over, and `TranscriptSentenceRow.voiceTag.test.tsx` says so:
      // the glyph is 9 px, the smallest ink in the row, and the palette was
      // re-derived for 4.5:1 at the 13 px name (LUM-0164) — not at 9 px. And the
      // letter is what makes two unnamed speakers distinguishable with no colour
      // at all, which is what a colour-blind reader or forced-colours mode sees.
      // The real mismatch was between surfaces, not inside this tag: four views
      // sorted speakers independently of the transcript's sticky order.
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
