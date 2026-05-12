/**
 * Detect which lines of a recap section have been manually edited away
 * from the LLM-generated original.
 *
 * The contract is intentionally simple:
 *   - "Lines" are the result of splitting on `\n`, trimming, and dropping
 *     empty / pure-whitespace lines.
 *   - A current line is "edited" when its trimmed form is NOT present in
 *     the set of trimmed lines from `originalContent`.
 *   - Order, indent, and inline citation brackets are NOT normalised
 *     beyond `trim()` — the comparison is exact text. This is intentional:
 *     small edits (typo fix, removing a citation, tightening wording) all
 *     count as a manual change, which is what we want to surface in the UI.
 *
 * Returns a `Set<string>` of trimmed line content so callers can ask
 * `edited.has(line.trim())` in O(1) when walking ProseMirror nodes.
 *
 * If `originalContent` is null / empty (e.g. a section the user wrote
 * from scratch with no LLM seed) every non-blank current line counts as
 * edited — which matches the visual intent ("this whole section is
 * human-authored").
 */

export interface EditedLineDetection {
  /** Trimmed text of lines in `currentContent` that don't match any
   * original line. Empty when the section is unchanged. */
  editedLines: Set<string>;
  /** True when at least one line differs (handy for cheap "is this
   * section dirty?" checks at the section header level). */
  hasEdits: boolean;
}

function splitTrimmedLines(text: string | null | undefined): string[] {
  if (!text) return [];
  return text
    .replace(/\r\n/g, '\n')
    .split('\n')
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
}

export function detectEditedLines(
  currentContent: string | null | undefined,
  originalContent: string | null | undefined
): EditedLineDetection {
  const currentLines = splitTrimmedLines(currentContent);
  if (currentLines.length === 0) {
    return { editedLines: new Set(), hasEdits: false };
  }
  const originalSet = new Set(splitTrimmedLines(originalContent));
  const edited = new Set<string>();
  for (const line of currentLines) {
    if (!originalSet.has(line)) edited.add(line);
  }
  return { editedLines: edited, hasEdits: edited.size > 0 };
}

/**
 * Human-readable "edited X ago" label for tooltips.
 *
 * `manuallyEditedAt` is the **Rust-side `now_ms()`** epoch (UTC ms). We
 * keep this formatter colocated with `detectEditedLines` so the UI
 * tooltip stays consistent across the editor and any future
 * "edit log" surfaces.
 *
 * `nowMs` is parametrised so the test suite can pin time without
 * mocking `Date.now`.
 */
export function formatRelativeEditedAt(
  manuallyEditedAt: number | null | undefined,
  nowMs: number = Date.now()
): string {
  if (manuallyEditedAt == null || !Number.isFinite(manuallyEditedAt)) return '';
  const diffMs = Math.max(0, nowMs - manuallyEditedAt);
  const sec = Math.floor(diffMs / 1000);
  if (sec < 5) return 'Edited just now';
  if (sec < 60) return `Edited ${sec} seconds ago`;
  const min = Math.floor(sec / 60);
  if (min < 60) return `Edited ${min} ${min === 1 ? 'minute' : 'minutes'} ago`;
  const hr = Math.floor(min / 60);
  if (hr < 24) return `Edited ${hr} ${hr === 1 ? 'hour' : 'hours'} ago`;
  const day = Math.floor(hr / 24);
  if (day < 7) return `Edited ${day} ${day === 1 ? 'day' : 'days'} ago`;
  // Older than a week — fall back to an absolute date so the tooltip
  // stays meaningful and avoids "37 days ago" feel.
  try {
    return `Edited ${new Date(manuallyEditedAt).toLocaleDateString()}`;
  } catch {
    return 'Edited';
  }
}
