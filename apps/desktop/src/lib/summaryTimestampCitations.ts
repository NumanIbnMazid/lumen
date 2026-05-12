/**
 * Inline timestamp citation parser for recap bullets.
 *
 * The LLM is now instructed (see
 * `apps/sidecar/lumen_ai/prompt_library/summarize/json_contract.md`) to
 * append bracketed time references to bullets it can ground in specific
 * transcript spans. The desktop renders these brackets as clickable jump
 * targets (Audio Playback + Transcript), so this parser is the single
 * source of truth for what shapes are recognised.
 *
 * Accepted forms inside the `[…]`:
 *   - `MM:SS`                       single instant
 *   - `MM:SS-MM:SS`                 contiguous span
 *   - `MM:SS-MM:SS, MM:SS-MM:SS`    multiple ranges, comma-separated
 *   - `HH:MM:SS`                    instant in a long meeting
 *   - `HH:MM:SS-HH:MM:SS`           span in a long meeting
 *   - Any mix of the above inside a single bracket group
 *
 * Rejected (treated as plain text — NOT a citation):
 *   - `[N/A]`, `[??:??]`, `[unknown]`, empty `[]`
 *   - `MM` or `SS` out of range (`60+`)
 *   - Stray whitespace inside the time tokens (`MM : SS`)
 *   - Mixing comma + dash without ranges (`MM:SS,MM:SS-MM:SS`) — accepted as
 *     "instant, range" because that is a sensible mix; mixed instants and
 *     ranges in the same bracket are fine
 *   - Anything outside `[]` (the parser never strips brackets that don't
 *     fully match a valid citation; the visible text is left alone)
 *
 * All times normalise to **milliseconds from the start of the recording**.
 */

/**
 * Milliseconds added to recap citation times when opening **Audio Playback**
 * only.
 *
 * The LLM emits citations in second-resolution `MM:SS` form, so the parsed
 * ms is the **start of that whole second** — anywhere from ~500 ms before
 * to ~500 ms after the utterance's audible onset. ASR utterance boundaries
 * also rarely line up cleanly with the LLM's chosen cue. Without a forward
 * bias, `sentenceIndexAtPlayhead(t, 'latest-contained')` can resolve to
 * the **previous** sentence — its `[start, end]` window still contains the
 * floor-of-second value — and karaoke flashes that line before the
 * playhead crosses into the cited utterance and we re-highlight.
 *
 * 1500 ms is large enough to clear the boundary in every realistic case
 * (typical conversational utterances last ≥ 2 s) while staying inside the
 * cited sentence so we never overshoot into the **next** one. Tune here
 * if the LLM ever moves to sub-second citations.
 */
export const RECAP_CITATION_PLAYBACK_SEEK_OFFSET_MS = 1500;

/**
 * Floors the source ms, adds {@link RECAP_CITATION_PLAYBACK_SEEK_OFFSET_MS},
 * and clamps at zero — use for `?t=` when navigating Recap → playback.
 */
export function applyRecapCitationPlaybackSeekMs(ms: number): number {
  return Math.max(0, Math.floor(ms) + RECAP_CITATION_PLAYBACK_SEEK_OFFSET_MS);
}

export interface CitationRange {
  /** Inclusive start in ms (0-based from recording start). */
  startMs: number;
  /**
   * End in ms. `null` for instants (`MM:SS` with no dash partner).
   * The audio jump target uses `startMs`; the transcript highlight prefers
   * `endMs ?? startMs`.
   */
  endMs: number | null;
  /**
   * Exact substring inside the citation that produced this range
   * (e.g. `00:24-02:17`). Useful for tooltips / aria labels.
   */
  label: string;
}

export interface ParsedCitation {
  /** The full matched substring including outer `[` and `]`. */
  rawText: string;
  /** Position of the opening `[` in the source text. */
  index: number;
  /** Number of characters consumed (`rawText.length`). */
  length: number;
  /** One or more ranges, in source order. */
  ranges: CitationRange[];
}

/**
 * Citation outer regex. Captures `[` … `]` greedily-but-bounded:
 *   - At least one digit-ish or colon character inside
 *   - No `[`, `]`, or `\n` inside (so we never span lines)
 *
 * The interior is validated by `parseInteriorRanges` below — we intentionally
 * over-match here so the caller can reject and leave the bracketed text in
 * place when the interior is bogus.
 */
const CITATION_OUTER_RE = /\[([^\[\]\n]+)\]/g;

/**
 * One token inside the citation. Accepts:
 *   - `MM:SS` (MM 0–59 logically, but two- or three-digit MM is fine for
 *     very long sessions like 120:05 — we don't cap MM)
 *   - `H:MM:SS` / `HH:MM:SS` (hours optional, MM & SS strictly 0–59)
 *
 * SS is always 0–59. For MM we allow 0–59 in the H:MM:SS form (strict
 * sexagesimal) and 0–999 in the bare MM:SS form (so a 90-min meeting can
 * cite `92:14` if the model prefers that shape over `01:32:14`).
 */
const TOKEN_RE = /^(?:(\d{1,3}):)?(\d{1,3}):(\d{2})$/;

function tokenToMs(token: string, allowBareMmSs: boolean): number | null {
  const trimmed = token.trim();
  const m = TOKEN_RE.exec(trimmed);
  if (!m) return null;
  const hoursStr = m[1];
  const middleStr = m[2];
  const secStr = m[3];
  if (middleStr === undefined || secStr === undefined) return null;
  const secs = Number(secStr);
  if (!Number.isFinite(secs) || secs < 0 || secs > 59) return null;
  if (hoursStr !== undefined) {
    // `H[H]:MM:SS` form — minutes must be sexagesimal.
    const hours = Number(hoursStr);
    const mins = Number(middleStr);
    if (!Number.isFinite(hours) || hours < 0) return null;
    if (!Number.isFinite(mins) || mins < 0 || mins > 59) return null;
    return ((hours * 60 + mins) * 60 + secs) * 1000;
  }
  // `MM:SS` form — allow MM up to 999 only when the caller permits it
  // (the bare bracket shape). When we're parsing the *second* half of a
  // range and the first half had hours, we require sexagesimal MM here too;
  // that case is handled by `allowBareMmSs = false`.
  const mins = Number(middleStr);
  if (!Number.isFinite(mins) || mins < 0) return null;
  if (!allowBareMmSs && mins > 59) return null;
  return (mins * 60 + secs) * 1000;
}

/**
 * Parse the inside of a citation bracket (without the `[` `]`) into ranges.
 * Returns `null` if any segment is unparseable — callers should then treat
 * the original `[…]` as plain prose and skip badge insertion for it.
 */
function parseInteriorRanges(interior: string): CitationRange[] | null {
  const trimmed = interior.trim();
  if (!trimmed) return null;
  const segments = trimmed.split(/\s*,\s*/);
  const out: CitationRange[] = [];
  for (const seg of segments) {
    const segTrim = seg.trim();
    if (!segTrim) return null;
    if (segTrim.includes('-')) {
      // Range. Split on a single `-`. If there is more than one `-` we
      // reject (a recap should never produce ambiguous shapes like
      // `01-02-03` and we'd rather show the raw text than guess).
      const dashCount = (segTrim.match(/-/g) ?? []).length;
      if (dashCount !== 1) return null;
      const [startTok, endTok] = segTrim.split('-');
      if (!startTok || !endTok) return null;
      const hasHoursStart = startTok.split(':').length >= 3;
      const hasHoursEnd = endTok.split(':').length >= 3;
      // If start has hours, end must too — otherwise the range is
      // ambiguous and we reject so the surrounding text is left as-is.
      if (hasHoursStart !== hasHoursEnd) return null;
      const startMs = tokenToMs(startTok, /* allowBareMmSs */ !hasHoursStart);
      const endMs = tokenToMs(endTok, /* allowBareMmSs */ !hasHoursEnd);
      if (startMs == null || endMs == null) return null;
      if (endMs < startMs) return null;
      out.push({ startMs, endMs, label: segTrim });
    } else {
      const hasHours = segTrim.split(':').length >= 3;
      const startMs = tokenToMs(segTrim, /* allowBareMmSs */ !hasHours);
      if (startMs == null) return null;
      out.push({ startMs, endMs: null, label: segTrim });
    }
  }
  return out.length > 0 ? out : null;
}

/**
 * Walk `text` and return every citation found, in source order. The
 * `index` / `length` pair on each match is suitable for ProseMirror
 * decoration placement.
 *
 * Brackets whose interior fails validation are silently skipped — the
 * surrounding text is left intact so the user still sees what the model
 * produced.
 */
export function parseTimestampCitations(text: string): ParsedCitation[] {
  if (!text || typeof text !== 'string') return [];
  const out: ParsedCitation[] = [];
  CITATION_OUTER_RE.lastIndex = 0;
  let m: RegExpExecArray | null = CITATION_OUTER_RE.exec(text);
  while (m) {
    const fullText = m[0];
    const interior = m[1];
    if (interior !== undefined) {
      const ranges = parseInteriorRanges(interior);
      if (ranges) {
        out.push({
          rawText: fullText,
          index: m.index,
          length: fullText.length,
          ranges,
        });
      }
    }
    m = CITATION_OUTER_RE.exec(text);
  }
  return out;
}

/**
 * Friendly label for a single time in ms. Always emits `MM:SS` for ≤59 min,
 * `H:MM:SS` for longer recordings. Used for badge `aria-label` / `title`.
 */
export function formatTimestampLabel(ms: number): string {
  if (!Number.isFinite(ms) || ms < 0) return '00:00';
  const totalSec = Math.floor(ms / 1000);
  const hours = Math.floor(totalSec / 3600);
  const mins = Math.floor((totalSec % 3600) / 60);
  const secs = totalSec % 60;
  const pad = (n: number, w = 2) => String(n).padStart(w, '0');
  if (hours > 0) return `${hours}:${pad(mins)}:${pad(secs)}`;
  return `${pad(mins)}:${pad(secs)}`;
}

/**
 * Friendly label for a whole range — `00:24` for an instant, `00:24-02:17`
 * for a span. Powered by the `label` already attached to each range, but
 * normalised so a model that wrote `0:24-2:17` shows up as `00:24-02:17`.
 */
export function formatCitationRange(range: CitationRange): string {
  if (range.endMs == null) return formatTimestampLabel(range.startMs);
  return `${formatTimestampLabel(range.startMs)}-${formatTimestampLabel(range.endMs)}`;
}

/**
 * Remove every valid `[MM:SS-...]` citation (and the single whitespace
 * that precedes it, when present) from `text`. Used when the user
 * copies the recap to the clipboard so the brackets don't pollute the
 * destination document.
 *
 * Invalid bracketed text is left untouched — `[N/A]`, `[??:??]`,
 * Markdown reference shapes like `[label][id]`, etc. don't match the
 * citation grammar and so are not citations to strip.
 *
 * Newlines and other whitespace are preserved; we only consume **one**
 * leading space character to keep the bullet text natural after the
 * citation goes away. Trailing punctuation (the LLM is told to place
 * citations after the period) is also preserved.
 */
export function stripTimestampCitations(text: string): string {
  if (!text || typeof text !== 'string') return text;
  const cites = parseTimestampCitations(text);
  if (cites.length === 0) return text;
  // Walk in reverse so each splice doesn't shift earlier indices.
  let out = text;
  for (let i = cites.length - 1; i >= 0; i--) {
    // biome-ignore lint/style/noNonNullAssertion: bounded loop index
    const c = cites[i]!;
    let from = c.index;
    // Consume one immediately-preceding space so removing `foo [00:30].`
    // leaves `foo.`, not `foo .`.
    if (from > 0 && out.charAt(from - 1) === ' ') from -= 1;
    out = out.slice(0, from) + out.slice(c.index + c.length);
  }
  return out;
}
