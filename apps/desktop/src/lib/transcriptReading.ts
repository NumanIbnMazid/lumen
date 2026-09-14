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
