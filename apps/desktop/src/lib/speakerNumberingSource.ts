/**
 * The speakers a meeting's "Speaker N" numbers run over, as the one hook that reads the
 * speaker list last saw them (LUM-0329).
 *
 * The number is a speaker's place in an order shared by every live view. Each view used to
 * build that order from the speakers it was handed, which are the ones on show. A speaker
 * the list is resting (small, and silent for a while) is not on show, so it fell out of
 * the order: everybody after it moved down a number and a colour, and on its next line it
 * came back with a new number at the end. Holding its place needs the resting speakers
 * too, and two of the views only ever receive the shown ones as a prop. So the hook that
 * reads the list publishes the whole order here, and every view numbers from it.
 *
 * Plain module state, written while rendering, like the sticky order itself: every write
 * for the same list gives the same value, and a view always reads it after the hook above
 * it (or in it) has written.
 */
const MAX_MEETINGS = 4;
const published = new Map<string, string[]>();

function sameOrder(a: string[], b: string[]): boolean {
  return a.length === b.length && a.every((id, index) => id === b[index]);
}

/** Record the order for a meeting. An unchanged order keeps its array, so memos hold. */
export function publishSpeakerNumberingOrder(meetingId: string, order: string[]): void {
  const previous = published.get(meetingId);
  if (previous && sameOrder(previous, order)) return;
  published.delete(meetingId);
  published.set(meetingId, order);
  // A few meetings at most are open at once; the oldest entry goes first.
  for (const stale of published.keys()) {
    if (published.size <= MAX_MEETINGS) break;
    published.delete(stale);
  }
}

/** The order last published for a meeting, or `undefined` when nothing reads its speakers. */
export function publishedSpeakerNumberingOrder(
  meetingId: string | null | undefined
): string[] | undefined {
  return meetingId ? published.get(meetingId) : undefined;
}

/** Test-only: forget every published order. */
export function resetSpeakerNumberingSourceForTests(): void {
  published.clear();
}
