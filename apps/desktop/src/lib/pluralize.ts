//! Tiny count-label helper so counts read grammatically ("1 file", "2 files")
//! instead of the hand-rolled `n === 1 ? …` ternaries scattered across the UI.

/**
 * `"{count} {singular|plural}"`. The plural defaults to `singular + "s"`; pass an
 * explicit plural for irregular nouns (e.g. `pluralize(n, "entry", "entries")`).
 */
export function pluralize(count: number, singular: string, plural = `${singular}s`): string {
  return `${count} ${count === 1 ? singular : plural}`;
}
