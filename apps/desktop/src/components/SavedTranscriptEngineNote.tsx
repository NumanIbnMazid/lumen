/**
 * LUM-0224 (option B) — a saved transcript says what it actually is.
 *
 * Where a row breaks (`turn_key`) and who owns it (`speaker_id`) are written
 * into `transcript_segment` at capture time and never revisited: there is no
 * `UPDATE` of `turn_key` anywhere in the tree, opening a meeting that is not
 * recording skips the live buffer entirely, and the one function that could
 * re-attribute has a single caller — the live embedding worker. So every
 * speaker or boundary improvement shipped from now on is invisible for every
 * meeting recorded before it.
 *
 * Nothing on screen said so, and the interface argues the opposite: per-line
 * speaker correction genuinely works here, which reads as "this document is
 * still live". Three rounds of debugging were spent on a defect that had
 * already been fixed, because the same saved meeting was reopened and showed
 * the same old result — exactly as it must.
 *
 * Design constraints this deliberately satisfies:
 *
 * - **A statement, not an alarm.** Nobody did anything wrong, so there is no
 *   icon, no status colour, no `role="alert"`, and no focus movement. It is a
 *   state label in the same chrome band that carries the "Live" pill during
 *   capture, so live and saved read as a matched pair.
 * - **It cannot nag.** It has no state at all: nothing to dismiss, nothing to
 *   come back, no timer, no animation. What people fight is a banner they must
 *   close; this cannot be closed because there is nothing to close.
 * - **It is never announced twice.** It sits outside every live region — the
 *   only one on this surface is `LiveTranscriptAnnouncer`, which is silent on a
 *   saved meeting anyway. A screen reader meets it once, in reading order,
 *   before the first transcript line.
 * - **It is true in both directions.** The frozen thing is the per-row
 *   assignment, not the displayed name: renaming a speaker still updates every
 *   line of that voice, and a per-line correction still sticks. Hence "who said each
 *   line" rather than "speaker labels", and hence the second sentence. Do not shorten either one into "speaker labels are
 *   frozen" — that would be false.
 *
 * When option A ("Re-run speaker identification") ships, this sentence becomes
 * false and must be deleted in the same patch. That is why it lives in one
 * component with one mount point and no props: the replacement is one file.
 */

/**
 * Exported so a future option-A patch can find every reference from one symbol,
 * and so tests assert the shipped wording rather than a paraphrase of it.
 */
export const SAVED_TRANSCRIPT_ENGINE_NOTE =
  'Saved transcript — Lumen does not listen to this recording again. Who said each line was ' +
  'decided while it was recorded, and later speaker improvements do not change it. Your own ' +
  'corrections and names still apply.';

export function SavedTranscriptEngineNote() {
  return (
    <p
      data-testid="saved-transcript-engine-note"
      /*
       * `shrink-0` matters at 400% zoom (WCAG 1.4.10): the shell is a flex
       * column whose list child is `flex-1`, so without it this wraps to three
       * or four lines and then gets squeezed instead of pushing the list down.
       * It is a sibling *under* the header row rather than a child of it for
       * the same reason — that row is `justify-between` and its line count has
       * no `shrink-0`, so a long sentence inside it would crush the count.
       */
      className="shrink-0 border-b px-4 py-1.5 text-[11px] leading-snug"
      style={{
        borderColor: 'var(--lumen-glass-border)',
        // Not `--lumen-text-muted`: that is 0.40 alpha and reserved for 10px
        // counts, well under the 4.5:1 body-text minimum on the glass surface.
        // This is a sentence meant to be read, so it takes the same token
        // `SessionRecoveryAction` settled on for 11px prose (LUM-0152).
        color: 'var(--lumen-text-secondary)',
      }}
    >
      {SAVED_TRANSCRIPT_ENGINE_NOTE}
    </p>
  );
}
