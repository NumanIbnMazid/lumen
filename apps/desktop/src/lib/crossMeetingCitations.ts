/**
 * Tagged cross-meeting citations (LUM-0059): `[S<n> MM:SS]` or
 * `[S<n> MM:SS-MM:SS]`, where `S<n>` names a retrieved snippet. The tag is
 * what makes a citation resolvable to the RIGHT meeting — a bare `[MM:SS]`
 * is ambiguous across meetings and is not linkified here (the Rust guard
 * already refuses answers that use it).
 */

/** Mirror of the Rust `CrossMeetingSnippet` (serde snake_case). */
export interface CrossMeetingSnippet {
  meeting_id: string;
  meeting_title: string | null;
  meeting_created_at: number;
  start_ms: number;
  end_ms: number;
  text: string;
}

/** Mirror of the Rust `CrossMeetingAnswer`. */
export interface CrossMeetingAnswer {
  reply: string;
  snippets: CrossMeetingSnippet[];
}

export interface CrossMeetingCitation {
  /** Byte index of `[` in the source text. */
  index: number;
  length: number;
  /** 1-based snippet number from the `S<n>` tag. */
  snippet: number;
  startMs: number;
  endMs: number | null;
  /** Text inside the brackets, e.g. `S2 04:12-04:48`. */
  rawInner: string;
}

const CITATION_RE = /\[S(\d+)\s+(\d{1,3}):(\d{2})(?:-(\d{1,3}):(\d{2}))?\]/g;

/** All tagged citations in `text`, in order. Malformed tags are ignored. */
export function parseCrossMeetingCitations(text: string): CrossMeetingCitation[] {
  const out: CrossMeetingCitation[] = [];
  for (const match of text.matchAll(CITATION_RE)) {
    const [whole, snippet, mm, ss, mm2, ss2] = match;
    if (!snippet || !mm || !ss) continue;
    out.push({
      index: match.index ?? 0,
      length: whole.length,
      snippet: Number(snippet),
      startMs: (Number(mm) * 60 + Number(ss)) * 1000,
      endMs: mm2 && ss2 ? (Number(mm2) * 60 + Number(ss2)) * 1000 : null,
      rawInner: whole.slice(1, -1),
    });
  }
  return out;
}

/**
 * Replaces each resolvable tagged citation with a Markdown link
 * `[<label>](#lumen-xm-<snippetIndex>-<startMs>)`. Citations pointing at a
 * snippet index outside `snippets` are left as plain text (never a dead link).
 * The `#lumen-xm-…` href survives `sanitizeAssistantHtml` the same way the
 * per-session `#lumen-evidence-…` links do — resolve it on click via
 * [`resolveCrossMeetingHref`].
 */
export function linkifyCrossMeetingCitations(
  text: string,
  snippets: readonly CrossMeetingSnippet[]
): string {
  const citations = parseCrossMeetingCitations(text);
  let result = text;
  for (let i = citations.length - 1; i >= 0; i -= 1) {
    const citation = citations[i];
    if (!citation) continue;
    if (citation.snippet < 1 || citation.snippet > snippets.length) continue;
    const replacement = `[${citation.rawInner}](#lumen-xm-${citation.snippet}-${citation.startMs})`;
    result =
      result.slice(0, citation.index) +
      replacement +
      result.slice(citation.index + citation.length);
  }
  return result;
}

export interface ResolvedCrossMeetingTarget {
  meetingId: string;
  startMs: number;
}

/** Resolves a `#lumen-xm-<snippetIndex>-<startMs>` href to its meeting. */
export function resolveCrossMeetingHref(
  href: string,
  snippets: readonly CrossMeetingSnippet[]
): ResolvedCrossMeetingTarget | null {
  const match = href.match(/^#lumen-xm-(\d+)-(\d+)$/);
  if (!match?.[1] || !match[2]) return null;
  const snippet = snippets[Number(match[1]) - 1];
  if (!snippet) return null;
  return { meetingId: snippet.meeting_id, startMs: Number(match[2]) };
}
