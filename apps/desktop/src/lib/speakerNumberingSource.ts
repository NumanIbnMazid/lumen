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
 * for the same list gives the same value, and a view reads it after the hook above it (or
 * in it) has written. With two readers of one meeting a view can for one render number from
 * the other reader's newer list; they agree again when its own load lands. A hook publishes
 * only a list it has loaded: one that has just
 * mounted has nothing to say yet, and its empty list must not replace the order another
 * reader of the same meeting already published. An order lives as long as something reads
 * the meeting's speakers.
 */
const published = new Map<string, string[]>();
const readers = new Map<string, number>();

function sameOrder(a: string[], b: string[]): boolean {
  return a.length === b.length && a.every((id, index) => id === b[index]);
}

/** Record the order for a meeting. An unchanged order keeps its array, so memos hold. */
export function publishSpeakerNumberingOrder(meetingId: string, order: string[]): void {
  const previous = published.get(meetingId);
  if (previous && sameOrder(previous, order)) return;
  published.set(meetingId, order);
}

/**
 * Count one reader of a meeting's speakers in, and return how to count it out again. When
 * the last reader of a meeting is gone its order is forgotten, so a view that outlives the
 * readers numbers from what it was handed, as it did before there was a published order.
 */
export function retainSpeakerNumberingOrder(meetingId: string): () => void {
  readers.set(meetingId, (readers.get(meetingId) ?? 0) + 1);
  let released = false;
  return () => {
    if (released) return;
    released = true;
    const left = (readers.get(meetingId) ?? 1) - 1;
    if (left > 0) {
      readers.set(meetingId, left);
      return;
    }
    readers.delete(meetingId);
    published.delete(meetingId);
  };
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
  readers.clear();
}
