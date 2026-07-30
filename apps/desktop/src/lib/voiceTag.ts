/**
 * Voice tags — the non-colour differentiator for unnamed live speakers (LUM-0134).
 *
 * While a session is live, diarization routinely produces clusters the backend
 * has not promoted yet. Every one of those rows renders the *same* literal
 * label, `Unknown speaker`, so the only thing separating two different people
 * on screen is the coloured dot. That fails colour-vision-deficient users
 * outright and reads as duplicated rows to everyone else.
 *
 * A voice tag is a short letter that keys off the **diarization speaker id**,
 * never off the display name — a name-derived marker (initials, for instance)
 * collapses to one value for every unnamed speaker, which is the defect itself.
 *
 * Letters, not numbers: `Speaker N` numbering is reserved for speakers the
 * backend projection has actually promoted (LUM-0128/0129 — provisional
 * speakers must not be presented as identities). A letter cannot be mistaken
 * for that numbering, so the tag distinguishes without naming.
 */

const ALPHABET = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ';

/**
 * Slot index → tag. Spreadsheet-style so it never runs out: A…Z, AA, AB, …
 * Negative / non-finite input is clamped to the first slot rather than
 * throwing — a marker is decoration on a hot render path, never a hard error.
 */
export function voiceTagLabel(index: number): string {
  if (!Number.isFinite(index) || index < 0) return 'A';
  let n = Math.floor(index);
  let out = '';
  for (;;) {
    out = (ALPHABET[n % 26] ?? 'A') + out;
    n = Math.floor(n / 26) - 1;
    if (n < 0) break;
  }
  return out;
}

/**
 * Fold newly-seen speaker ids into the tag order **append-only**.
 *
 * A tag that swaps mid-meeting is worse than no tag at all: the user has
 * already learned "the one marked B keeps interrupting". Unlike
 * `stickyNumberingOrder`, which drops ids the backend merged away, this never
 * removes or reorders — a retired cluster simply keeps its retired letter so no
 * later speaker inherits it.
 *
 * Returns `previous` itself when nothing new arrived, so callers can key
 * memoised render callbacks on the result.
 */
export function mergeVoiceTagOrder(
  previous: string[],
  incoming: readonly string[],
  eligibleSpeakerIds?: ReadonlySet<string>,
  maxTags = Number.POSITIVE_INFINITY
): string[] {
  let next: string[] | null = null;
  const seen = new Set(previous);
  const limit = Number.isFinite(maxTags)
    ? Math.max(0, Math.floor(maxTags))
    : Number.POSITIVE_INFINITY;
  for (const id of incoming) {
    if (!id || seen.has(id)) continue;
    if (eligibleSpeakerIds && !eligibleSpeakerIds.has(id)) continue;
    if (seen.size >= limit) break;
    seen.add(id);
    next ??= previous.slice();
    next.push(id);
  }
  return next ?? previous;
}

/**
 * Tag for one diarization cluster, or `null` when the row carries no speaker id
 * at all (nothing to distinguish).
 *
 * An id that is not in `order` yet takes the **next free slot**. The only row
 * that can hold an unseen id is the in-flight partial tail, and that slot is
 * exactly the one its first final will claim, so a brand-new voice does not
 * flicker from one letter to another the moment it finalizes.
 */
export function voiceTagForSpeaker(
  speakerId: string | null | undefined,
  order: readonly string[]
): string | null {
  if (!speakerId) return null;
  const index = order.indexOf(speakerId);
  return voiceTagLabel(index >= 0 ? index : order.length);
}

/** Screen-reader name for a voice tag — the dot it replaces was `aria-hidden`. */
export function voiceTagAccessibleLabel(tag: string): string {
  if (tag === '?') return 'Unresolved voice';
  return `Voice ${tag}`;
}
