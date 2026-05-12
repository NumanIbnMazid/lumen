# Brief 0013 — Inline timestamp citations + manual-edit indicators in recap

> **Status:** Implementation complete
> **Owner:** Numan Ibn Mazid
> **Tracks:** UX / LLM / DB / DESKTOP

## Problem

Two complaints, one feature:

1. **Recap bullets have no traceability.** The structured recap shows
   *what* was discussed but not *where* in the recording. Users can't
   confirm a claim by listening to that exact part of the meeting
   without re-reading the entire transcript. The LLM already sees
   `[MM:SS]` markers on every transcript line we feed it, and the
   schema asks for `start_time_s` / `end_time_s` per section, but the
   bullets themselves carry no timestamps.

2. **Manual edits are invisible.** The recap renders in a live TipTap
   editor that auto-syncs to disk; once the user touches a bullet there
   is no signal that the line is human-edited (as opposed to the
   LLM's original prose). Days later there is no way to tell which
   parts of the recap they revised.

## Design

### D1. Force the LLM to cite transcript spans inline

Update `apps/sidecar/lumen_ai/prompt_library/summarize/json_contract.md`
and `system_role.md` to mandate **inline timestamp citations** at the
end of every supportable bullet:

- Allowed forms (Markdown text):
  - `[MM:SS]` — instant
  - `[MM:SS-MM:SS]` — single range
  - `[MM:SS-MM:SS, MM:SS-MM:SS]` — multiple ranges, comma-separated
  - `[HH:MM:SS]` / `[HH:MM:SS-HH:MM:SS]` — long meetings
- Citation goes at the very end of the bullet, after the closing
  punctuation, prefixed by a single space.
- If the bullet generalises across the whole meeting (no specific
  span supports it) the model **must omit the bracket entirely** —
  never `[N/A]`, `[??:??]`, `[unknown]`, or empty `[]`.

This is purely a prompt change: the JSON schema is unchanged
(`content` is still GFM Markdown), so the recap pipeline downstream
keeps working even if the model occasionally produces a bullet with no
citation.

### D2. Parser + jump utility

New module `apps/desktop/src/lib/summaryTimestampCitations.ts`:

```ts
export interface ParsedCitation {
  /** `[MM:SS-MM:SS, MM:SS]` — the exact substring matched. */
  rawText: string;
  /** Index in the surrounding text where `[` sits. */
  index: number;
  /** Number of characters consumed (including the brackets). */
  length: number;
  ranges: { startMs: number; endMs: number | null }[];
}

export function parseTimestampCitations(text: string): ParsedCitation[];
export function formatTimestampLabel(ms: number): string;
```

The parser is permissive about hours / minutes / seconds and rejects
nonsense (`[hello]`, `[MM:SS]` with `MM > 59`, etc.). Pure function,
unit-tested.

### D3. TipTap inline jump badges

New ProseMirror plugin in `apps/desktop/src/lib/tiptap/citationBadges.ts`,
mounted by `SummaryMarkdownEditor.tsx`:

1. Walks the editor doc on every transaction.
2. For each text node, runs `parseTimestampCitations` and, for each
   match, creates a **`Decoration.widget`** placed immediately after
   the match end. The widget DOM is a small button group:
   - `🔊` (audio icon) → jumps to `/sessions/:id/playback?t=<startMs>` (Audio Playback tab, auto-play).
   - `📜` (transcript icon) → jumps to `/sessions/:id/echo?t=<startMs>` (Transcript tab, scroll + highlight).
3. Both callbacks are passed in from the parent via
   `SummaryMarkdownEditor` props, so the editor stays decoupled from
   `useNavigate`.
4. Widget decorations are *side-effect-free*: they don't change the
   document or the markdown, only add an inline visual element. The
   recap save path (`sync_summary_document`) sees identical Markdown
   before and after the badges are drawn.

The bracketed citation text itself stays visible in the editor (helps
verification, lets the user delete/edit it manually). The badges sit
to the **right** of the bracket so an empty citation cluster is
recognisable.

### D4. Manual-edit indicator

Persist the LLM-generated content per section so we can detect drift:

- `summary_section.original_content` (TEXT, nullable) — snapshot of
  the LLM-generated Markdown body at insert time.
- `summary_section.manually_edited_at` (INTEGER, nullable) — `now_ms()`
  at the first sync where the section's `content` diverged from
  `original_content`. Cleared back to `null` if the section reverts.

Storage rules (Rust):

- `insert_summary` writes both columns: `original_content = content`,
  `manually_edited_at = NULL`.
- `sync_summary_document` reads the existing section by position,
  preserves `original_content`, and:
  - If `content == original_content` → `manually_edited_at = NULL`.
  - If `content != original_content` and prior `manually_edited_at`
    is null → set to `now_ms()`.
  - Otherwise preserve the existing `manually_edited_at` (the user
    is still iterating; we keep the *first* divergence time, which
    is the most useful "this is no longer LLM output" signal).

Frontend rendering (`SummaryMarkdownEditor.tsx`):

A second ProseMirror plugin
(`apps/desktop/src/lib/tiptap/editMarkers.ts`) reads the same
`originalContent` per section and:

1. Splits the section's original body into trimmed lines, hashes
   each line into a `Set<string>`.
2. Walks paragraph / list-item nodes inside that section.
3. Lines whose trimmed text is **not** in the original set are
   decorated with class `.recap-line-edited`.
4. CSS adds a 2 px left-edge indicator on edited lines, and a hover
   tooltip showing "Edited <relative time>" derived from the
   section's `manuallyEditedAt`.

Edge cases handled:

- Generation-only state: every section has `manuallyEditedAt = null`
  → no markers.
- Whole-section rewrite: every line is "new" → every line marked
  (intended).
- Adding lines to a previously-LLM bullet: only the new lines are
  marked.
- Reverting a line to match the original verbatim → marker
  disappears.

### D5. Type & API surface (recap of frontend changes)

- `SummarySection` (in `SummaryMarkdownEditor.tsx` and consumers)
  gains `originalContent?: string | null` and
  `manuallyEditedAt?: number | null`.
- `SummaryMarkdownEditor` accepts `onJumpAudio(ms)` and
  `onJumpTranscript(ms)` props (passed through from
  `SessionRecapTab.tsx`, which wires them to `useNavigate`).
- `SessionRecapTab.tsx` reads `sections[].originalContent` and
  `sections[].manuallyEditedAt` from the existing `get_summary` row
  and threads them into the editor.

## Acceptance criteria

1. New recaps for any built-in or custom template render with inline
   `[MM:SS-MM:SS]` citations on bullets that map to a specific
   transcript range, and **no** placeholder citation on bullets that
   generalise.
2. Each citation has two clickable icons. Clicking the speaker icon
   jumps the user into Audio Playback and starts playback at the
   citation's start time. Clicking the transcript icon jumps into
   Transcript and scrolls/highlights the matching sentence.
3. Edits to a bullet (typing, deleting, full rewrite) immediately
   show a per-line "edited" marker; hovering reveals a tooltip with
   the relative time of the first divergence for that section.
4. Reverting an edit back to the original text removes the marker.
5. Recap save flow (`sync_summary_document`) preserves
   `original_content` for every section across the save cycle and
   stamps `manually_edited_at` correctly.
6. Citation badges are theme-correct on all three themes
   (`midnight`, `eclipse`, `daybreak`); the edit marker is too.
7. New tests pass:
   - Vitest unit tests for `parseTimestampCitations`.
   - Vitest unit tests for the line-diff helper.
   - Rust unit tests covering the new persistence semantics
     (`original_content` preservation + `manually_edited_at`
     transitions).

## Risk & mitigation

- **LLM compliance.** The model may occasionally drop the citation
  bracket. The parser handles "no citation" gracefully (no badge,
  no error). Worst case: a bullet looks like before this feature.
- **TipTap interference.** Widget decorations are non-document
  DOM; clicks inside them are not editor input. We `stopPropagation`
  on the badge buttons so TipTap doesn't move the cursor when a
  badge is clicked.
- **Edit marker noise.** A long recap could end up with most lines
  marked after a full rewrite; that is the intended signal, not a
  bug. The CSS treatment is intentionally subtle (left edge tint,
  no full-row highlight) so the recap is still readable.
- **Migration safety.** The new columns are nullable; existing rows
  on disk get `NULL` for both, which renders as "no marker" — same
  visual as a fresh, un-edited recap, which matches expectation for
  historical recaps generated before this feature shipped.

## Follow-up — visibility, selection, and clipboard hygiene

A second round of user feedback added three requirements:

1. **Show / hide the timestamp pills** with a recap-toolbar toggle.
   Pills are **hidden by default**; the preference is persisted in
   `localStorage` under `lumen.recap.showCitations` (viewing preference
   only, not part of the saved recap). The TipTap citation extension
   gained an `enabled: boolean` option; the toolbar calls
   `pushCitationBadgesEnabled(view, enabled)` to flip it live without
   tearing down the editor. When the toggle is off the inline-hide
   decoration still applies, so the raw `[MM:SS-...]` text never
   re-appears — the recap simply reads timestamp-free.

2. **Pills are never part of text selection.** The cluster and every
   descendant carry `user-select: none` plus a `::selection {
   background: transparent }` rule, and the cluster wrap stays
   `contenteditable="false"`. Combined with the existing
   `Decoration.widget` (which is not part of the document), this means
   a multi-portion Cmd+drag selection skips the pills entirely and
   they never paint with the selection colour.

3. **Citations are stripped from clipboard payloads.**
   - The **"Copy all"** button runs the recap markdown through
     `stripTimestampCitations` before writing to the clipboard.
   - **Multi-portion Cmd+C** is intercepted by the citation extension:
     `clipboardTextSerializer` strips the bracket text from the
     `text/plain` payload, and a `handleDOMEvents.copy` hook
     re-serializes the slice via the schema's `DOMSerializer`, walks
     the fragment's text nodes to strip citations there too, and
     writes both `text/plain` and `text/html` itself.

`stripTimestampCitations(text)` lives in
`apps/desktop/src/lib/summaryTimestampCitations.ts` and ships with
ten dedicated Vitest cases covering single citations, multi-range
citations, citations at start / end of text, citations adjacent to
non-space characters, no-op text, and invalid bracket shapes
(`[N/A]`, Markdown references `[link][ref]`).

## Out of scope

- A timeline visualisation of `key_timestamps` (already on
  `SummaryPayload` but unrendered) — keep deferred.
- Per-line `manually_edited_at` (true line-level audit). The
  section-level timestamp is sufficient for the requested tooltip
  and avoids brittle line-tracking semantics under edit churn.
- A diff view showing exactly what changed since LLM generation.
