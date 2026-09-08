import type { TranscriptPresentation, TranscriptSegment } from '../hooks/useTranscript.js';
import type { GroupedSentences, Sentence, SentenceOwnershipSpan } from './transcript.js';
import { SENTENCE_END, backendTurnKey } from './transcriptTurns.js';

const encoder = new TextEncoder();
const FIELDS = [
  'turn_key',
  'source_id',
  'source_order',
  'source_bytes',
  'byte_start',
  'byte_end',
] as const;

/** Invalid lineage never hides text or grants speaker authority. */
export function normalizePresentation(value: unknown, text: string): TranscriptPresentation | null {
  if (
    !value ||
    typeof value !== 'object' ||
    Object.keys(value).length !== FIELDS.length ||
    !FIELDS.every((key) => Object.hasOwn(value, key))
  )
    return null;
  const p = value as TranscriptPresentation;
  if (
    typeof p.turn_key !== 'string' ||
    !/^turn-[0-9a-f]{32}$/.test(p.turn_key) ||
    typeof p.source_id !== 'string' ||
    !/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(p.source_id) ||
    ![p.source_order, p.source_bytes, p.byte_start, p.byte_end].every(Number.isSafeInteger) ||
    p.source_order <= 0 ||
    p.source_bytes <= 0 ||
    p.source_bytes > 65_536 ||
    p.byte_start < 0 ||
    p.byte_end <= p.byte_start ||
    p.byte_end > p.source_bytes ||
    encoder.encode(text).length !== p.byte_end - p.byte_start
  )
    return null;
  return Object.fromEntries(
    FIELDS.map((key) => [key, p[key]])
  ) as unknown as TranscriptPresentation;
}

export function presentationsEqual(
  a: TranscriptPresentation | null | undefined,
  b: TranscriptPresentation | null | undefined
): boolean {
  return a === b || (!a || !b ? !a && !b : FIELDS.every((key) => a[key] === b[key]));
}

type Member = { row: TranscriptSegment; p: TranscriptPresentation; index: number };

/** Reconstruct exact source bytes before joining independent final sources. */
function sentenceFor(members: Member[]): Sentence | null {
  if (members.length > 50_000) return null;
  const sources = new Map<string, Member[]>();
  for (const member of members) {
    const source = sources.get(member.p.source_id) ?? [];
    source.push(member);
    sources.set(member.p.source_id, source);
  }
  const ordered = [...sources.values()].sort(
    (a, b) => (a[0]?.p.source_order ?? 0) - (b[0]?.p.source_order ?? 0)
  );
  const orders = new Set<number>();
  const spans: SentenceOwnershipSpan[] = [];
  let text = '';
  let updatedAt: number | null = null;
  let reason: string | null = null;
  for (const source of ordered) {
    const first = source[0];
    if (!first || source.length > 512 || orders.has(first.p.source_order)) return null;
    orders.add(first.p.source_order);
    source.sort((a, b) => a.p.byte_start - b.p.byte_start);
    let cursor = 0;
    for (const { row, p } of source) {
      if (
        p.byte_start !== cursor ||
        p.source_bytes !== first.p.source_bytes ||
        p.source_order !== first.p.source_order
      )
        return null;
      cursor = p.byte_end;
      const separator = p.byte_start === 0 && text ? ' ' : '';
      const slice = separator + row.text;
      text += slice;
      const owner = row.speaker_id ?? row.speakerId ?? null;
      const acousticTurn = backendTurnKey(row);
      const previousSpan = spans.at(-1);
      if (
        previousSpan &&
        previousSpan.speakerId === owner &&
        previousSpan.turnKey === acousticTurn &&
        row.start_ms === previousSpan.endMs
      ) {
        previousSpan.segmentIds.push(row.id);
        previousSpan.endMs = row.end_ms;
        previousSpan.text += slice;
      } else {
        spans.push({
          id: row.id,
          segmentIds: [row.id],
          turnKey: acousticTurn,
          speakerId: owner,
          startMs: row.start_ms,
          endMs: row.end_ms,
          text: slice,
        });
      }
      const timestamp = row.speaker_updated_at ?? row.speakerUpdatedAt ?? null;
      if (timestamp != null && (updatedAt == null || timestamp >= updatedAt)) {
        updatedAt = timestamp;
        reason = row.speaker_update_reason ?? row.speakerUpdateReason ?? null;
      }
    }
    if (cursor !== first.p.source_bytes) return null;
  }
  const first = members[0];
  if (!first || !spans.length) return null;
  const owner = spans[0]?.speakerId ?? null;
  return {
    id: first.p.turn_key,
    turnKey: first.p.turn_key,
    displayKey: first.p.turn_key,
    speakerId: spans.every((span) => span.speakerId === owner) ? owner : null,
    text,
    startMs: Math.min(...spans.map((span) => span.startMs)),
    endMs: Math.max(...spans.map((span) => span.endMs)),
    speakerUpdatedAt: updatedAt,
    speakerUpdateReason: reason,
    isComplete: SENTENCE_END.test(text),
    ownershipSpans: spans,
  };
}

export function projectPresentationSentences(
  rows: TranscriptSegment[],
  legacy: (rows: TranscriptSegment[]) => GroupedSentences
): GroupedSentences {
  const sources = new Map<string, Member[]>();
  rows.forEach((row, index) => {
    const p = normalizePresentation(row.presentation, row.text);
    if (!p) return;
    const members = sources.get(p.source_id) ?? [];
    members.push({ row, p, index });
    sources.set(p.source_id, members);
  });
  const invalidSources = new Set<string>();
  const orders = new Map<number, string>();
  for (const [source, members] of sources) {
    members.sort((a, b) => a.p.byte_start - b.p.byte_start);
    const first = members[0];
    if (!first) continue;
    let frontier = 0;
    const ids = new Set<string>();
    const valid =
      members.length <= 512 &&
      first.row.id === source &&
      members.every(({ row, p }) => {
        const matches =
          p.turn_key === first.p.turn_key &&
          p.source_order === first.p.source_order &&
          p.source_bytes === first.p.source_bytes &&
          p.byte_start === frontier &&
          !ids.has(row.id);
        frontier = p.byte_end;
        ids.add(row.id);
        return matches;
      }) &&
      frontier === first.p.source_bytes;
    if (!valid) invalidSources.add(source);
    const previous = orders.get(first.p.source_order);
    if (previous) {
      invalidSources.add(previous);
      invalidSources.add(source);
    }
    orders.set(first.p.source_order, source);
  }
  const turns = new Map<string, Member[]>();
  for (const [source, members] of sources) {
    if (invalidSources.has(source)) continue;
    const key = members[0]?.p.turn_key;
    if (!key) continue;
    const turn = turns.get(key) ?? [];
    turn.push(...members);
    turns.set(key, turn);
  }
  for (const members of turns.values()) members.sort((a, b) => a.index - b.index);
  const accepted = new Map<number, { sentence: Sentence; order: number }>();
  const consumed = new Set<number>();
  for (const members of turns.values()) {
    const sentence = sentenceFor(members);
    if (!sentence) continue;
    const first = members[0];
    if (!first) continue;
    accepted.set(first.index, {
      sentence,
      order: Math.min(...members.map((m) => m.p.source_order)),
    });
    for (const member of members) consumed.add(member.index);
  }
  const output: Array<{ sentence: Sentence; index: number; order: number }> = [];
  let index = 0;
  while (index < rows.length) {
    const entry = accepted.get(index);
    if (entry) output.push({ ...entry, index });
    if (consumed.has(index)) {
      index++;
      continue;
    }
    const start = index;
    while (index < rows.length && !consumed.has(index)) index++;
    // Strip rejected metadata before invoking the ordinary compatibility lane.
    const grouped = legacy(rows.slice(start, index).map((row) => ({ ...row, presentation: null })));
    grouped.sentences.forEach((sentence, i) => {
      const position = start + (grouped.firstSegmentIndex[i] ?? 0);
      output.push({ sentence, index: position, order: rows[position]?.created_at ?? position });
    });
  }
  // All current rows have authoritative commit order; legacy/malformed rows
  // retain chronological compatibility order without inventing lineage.
  if (consumed.size === rows.length) output.sort((a, b) => a.order - b.order);
  return {
    sentences: output.map((entry) => entry.sentence),
    firstSegmentIndex: output.map((entry) => entry.index),
  };
}
