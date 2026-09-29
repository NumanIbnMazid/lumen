import type { Sentence } from './transcript.js';

/** A heading may stand for every word only when all source slices agree. */
export function hasUniformKnownSpeaker(sentence: Sentence): boolean {
  if (sentence.speakerId === null) return false;
  const spans = sentence.ownershipSpans;
  if (!spans) return true;
  return (
    spans.length > 0 &&
    spans.every((span) => span.speakerId === sentence.speakerId) &&
    spans.map((span) => span.text).join('') === sentence.text
  );
}

/**
 * Every source slice has the line's own speaker, named or not, so the heading
 * above the line already says everything a per-slice chip would.
 */
export function hasUniformSpeaker(sentence: Sentence): boolean {
  const spans = sentence.ownershipSpans;
  if (!spans) return true;
  return (
    spans.length > 0 &&
    spans.every((span) => span.speakerId === sentence.speakerId) &&
    spans.map((span) => span.text).join('') === sentence.text
  );
}

/**
 * A line nobody has decided yet: it has no speaker, and neither the engine nor
 * a reader has ever set or withdrawn one (a fresh row carries no update time or
 * reason). During a live recording these are the lines waiting for the
 * attributor (LUM-0287). A line the engine withdrew, or a reader marked as
 * nobody, carries a reason and is not waiting.
 */
export function isAwaitingSpeaker(sentence: Sentence): boolean {
  return (
    sentence.speakerId === null &&
    sentence.speakerUpdatedAt == null &&
    sentence.speakerUpdateReason == null &&
    (sentence.ownershipSpans?.every((span) => span.speakerId === null) ?? true)
  );
}
