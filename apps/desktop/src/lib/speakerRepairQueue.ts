import type { Speaker } from '../hooks/useSpeakers.js';
import { speakerIsUnidentified } from './speakerDisplay.js';

function firstSeenMs(s: Speaker): number {
  return s.created_at ?? s.createdAt ?? Number.MAX_SAFE_INTEGER;
}

/**
 * The low-confidence **repair queue** (LUM-0034 phase E): speakers the acoustic
 * engine's confidence gate declined to name, so they still show only a
 * diarization label (S1, S2, …). Surfacing these lets the user fix attribution
 * in one place instead of hunting through the transcript — and every fix flows
 * into the recompute-on-correction analytics (LUM-0052).
 *
 * A voice qualifies when it is still unidentified (no auto/manual name).
 * Ordered earliest-seen first so the queue matches the "Speaker N" numbering the
 * user sees in the transcript and speaker strip. Referentially cheap: returns a
 * fresh array only from the filtered set.
 */
export function speakersNeedingReview(speakers: readonly Speaker[]): Speaker[] {
  return speakers
    .filter((s) => speakerIsUnidentified(s))
    .slice()
    .sort((a, b) => firstSeenMs(a) - firstSeenMs(b));
}

/** How many voices still need identification (drives the queue badge/count). */
export function needsReviewCount(speakers: readonly Speaker[]): number {
  let n = 0;
  for (const s of speakers) if (speakerIsUnidentified(s)) n += 1;
  return n;
}
