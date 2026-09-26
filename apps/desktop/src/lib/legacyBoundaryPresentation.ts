import type { TranscriptPresentation, TranscriptSegment } from '../hooks/useTranscript.js';
import type { GroupingCache } from './incrementalGrouping.js';
import { normalizePresentation } from './transcriptPresentation.js';
import { backendTurnKey } from './transcriptTurns.js';

interface LegacyView {
  bindings: Map<string, TranscriptPresentation>;
  orders: Map<string, number>;
  nextOrder: number;
}
const views = new WeakMap<GroupingCache, LegacyView>();
const encoder = new TextEncoder();
const isBoundaryRepair = (row: TranscriptSegment) =>
  ['late_acoustic_boundary', 'late_acoustic_boundary_unknown'].includes(
    row.speaker_update_reason ?? row.speakerUpdateReason ?? ''
  );

/** View-only receipts for older streams which predate native presentation lineage. */
export function legacyBoundaryPresentation(
  cache: GroupingCache,
  next: TranscriptSegment[]
): { rows: TranscriptSegment[]; remember: (result: GroupingCache) => void } | null {
  const prior = views.get(cache);
  if (!prior && !next.some(isBoundaryRepair)) return null;
  const previousById = new Map(cache.segments.map((row, index) => [row.id, { row, index }]));
  const nextById = new Map(next.map((row, index) => [row.id, { row, index }]));
  if (previousById.size !== cache.segments.length || nextById.size !== next.length) return null;

  // A boundary split must conserve the exact source text and its entire time
  // interval. New children cannot borrow an existing source's identity.
  const replacements = new Map<string, TranscriptSegment[]>();
  for (const before of cache.segments) {
    const found = nextById.get(before.id);
    if (!found || !isBoundaryRepair(found.row) || found.row.meeting_id !== before.meeting_id)
      continue;
    if (
      before.text === found.row.text &&
      before.start_ms === found.row.start_ms &&
      before.end_ms === found.row.end_ms
    ) {
      if (backendTurnKey(before) !== backendTurnKey(found.row))
        replacements.set(before.id, [found.row]);
      continue;
    }
    if (found.row.start_ms !== before.start_ms) continue;
    const children: TranscriptSegment[] = [];
    let text = '';
    let end = before.start_ms;
    for (let i = found.index; i < next.length && children.length < 512; i++) {
      const child = next[i];
      if (
        !child ||
        !isBoundaryRepair(child) ||
        (i !== found.index && previousById.has(child.id)) ||
        child.meeting_id !== before.meeting_id ||
        child.language !== before.language ||
        child.start_ms !== end ||
        child.end_ms <= child.start_ms ||
        child.end_ms > before.end_ms
      )
        break;
      text += child.text;
      if (!before.text.startsWith(text)) break;
      children.push(child);
      end = child.end_ms;
      if (end === before.end_ms) {
        if (text === before.text) replacements.set(before.id, children);
        break;
      }
    }
  }
  if (!prior && replacements.size === 0) return null;
  const state: LegacyView = prior
    ? {
        bindings: new Map(prior.bindings),
        orders: new Map(prior.orders),
        nextOrder: prior.nextOrder,
      }
    : {
        bindings: new Map(),
        orders: new Map(cache.segments.map((row, index) => [row.id, index + 1])),
        nextOrder: cache.segments.length + 1,
      };
  const bindWhole = (row: TranscriptSegment, turnKey: string) => {
    if (row.text !== row.text.trim()) return null;
    let order = state.orders.get(row.id);
    if (order === undefined) {
      order = state.nextOrder++;
      state.orders.set(row.id, order);
    }
    const bytes = encoder.encode(row.text).length;
    return normalizePresentation(
      {
        turn_key: turnKey,
        source_id: row.id,
        source_order: order,
        source_bytes: bytes,
        byte_start: 0,
        byte_end: bytes,
      },
      row.text
    );
  };

  // Preserve only the already drawn container touched by a verified repair.
  // Source-specific correction fragments and keyless legacy grouping retain
  // their existing contracts; neither is evidence of a presentation turn.
  for (const id of replacements.keys()) {
    if (state.bindings.has(id)) continue;
    const index = previousById.get(id)?.index;
    if (index === undefined) continue;
    let low = 0;
    let high = cache.firstSegmentIndex.length;
    while (low < high) {
      const middle = Math.floor((low + high) / 2);
      if ((cache.firstSegmentIndex[middle] ?? Number.POSITIVE_INFINITY) <= index) low = middle + 1;
      else high = middle;
    }
    const sentenceIndex = low - 1;
    if (sentenceIndex < 0) continue;
    const sentence = cache.sentences[sentenceIndex];
    const turn = backendTurnKey(sentence);
    if (!sentence || turn === null || sentence.id !== turn) continue;
    const start = cache.firstSegmentIndex[sentenceIndex] ?? 0;
    const end = cache.firstSegmentIndex[sentenceIndex + 1] ?? cache.segments.length;
    const members = cache.segments.slice(start, end);
    const bindings = members.map((row) => bindWhole(row, turn));
    if (bindings.some((binding) => binding === null)) continue;
    members.forEach((row, i) => {
      const binding = bindings[i];
      if (binding) state.bindings.set(row.id, binding);
    });
  }

  const invalidTurns = new Set<string>();
  for (const [id, binding] of [...state.bindings]) {
    const before = previousById.get(id)?.row;
    const after = nextById.get(id)?.row;
    if (!before || !after) {
      invalidTurns.add(binding.turn_key);
      continue;
    }
    const children = replacements.get(id);
    if (children) {
      let offset = binding.byte_start;
      for (const child of children) {
        const bytes = encoder.encode(child.text).length;
        const split = normalizePresentation(
          { ...binding, byte_start: offset, byte_end: offset + bytes },
          child.text
        );
        offset += bytes;
        if (!split) invalidTurns.add(binding.turn_key);
        else state.bindings.set(child.id, split);
      }
      if (offset !== binding.byte_end) invalidTurns.add(binding.turn_key);
    } else if (
      before.meeting_id !== after.meeting_id ||
      before.language !== after.language ||
      before.text !== after.text ||
      before.start_ms !== after.start_ms ||
      before.end_ms !== after.end_ms
    ) {
      invalidTurns.add(binding.turn_key);
    }
  }
  for (const [id, binding] of state.bindings) {
    if (invalidTurns.has(binding.turn_key)) state.bindings.delete(id);
  }

  let lastExisting = -1;
  next.forEach((row, i) => {
    if (previousById.has(row.id)) lastExisting = i;
  });
  // A newly appended final can continue the active acoustic turn. It gets its
  // own source receipt, never a share of another source's text or ownership.
  for (let i = 0; i < next.length; i++) {
    const row = next[i];
    if (!row || previousById.has(row.id) || state.bindings.has(row.id)) continue;
    if (i < lastExisting) {
      const neighbors = [next[i - 1], next[i + 1]];
      for (const neighbor of neighbors) {
        const binding = neighbor && state.bindings.get(neighbor.id);
        if (binding) invalidTurns.add(binding.turn_key);
      }
      continue;
    }
    if (!state.orders.has(row.id)) state.orders.set(row.id, state.nextOrder++);
    const previous = next[i - 1];
    const binding = previous && state.bindings.get(previous.id);
    if (
      !previous ||
      !binding ||
      row.start_ms < previous.end_ms ||
      backendTurnKey(row) === null ||
      backendTurnKey(row) !== backendTurnKey(previous)
    )
      continue;
    const appended = bindWhole(row, binding.turn_key);
    if (appended) state.bindings.set(row.id, appended);
  }
  for (const [id, binding] of state.bindings) {
    if (invalidTurns.has(binding.turn_key)) state.bindings.delete(id);
  }
  if (state.bindings.size === 0) return null;
  for (const id of state.orders.keys()) if (!nextById.has(id)) state.orders.delete(id);
  const rows = next.map((row) => {
    const presentation = state.bindings.get(row.id);
    return presentation ? { ...row, presentation } : row;
  });
  return { rows, remember: (result) => views.set(result, state) };
}
