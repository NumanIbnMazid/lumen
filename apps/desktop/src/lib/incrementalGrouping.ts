import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { legacyBoundaryPresentation } from './legacyBoundaryPresentation.js';
import { sourceAttributionKind } from './sourceAttribution.js';
import { type Sentence, groupIntoSentencesWithSpans } from './transcript.js';
import { normalizePresentation } from './transcriptPresentation.js';
import { backendTurnKey } from './transcriptTurns.js';

/**
 * What the grouper remembers between transcript updates.
 *
 * `firstSegmentIndex[i]` is where `sentences[i]` began in `segments`. That is
 * the whole trick: it lets a change in the middle of the transcript reuse every
 * sentence that ended before it, instead of rebuilding the meeting.
 */
export interface GroupingCache {
  segments: TranscriptSegment[];
  sentences: Sentence[];
  firstSegmentIndex: number[];
}

export const EMPTY_GROUPING_CACHE: GroupingCache = {
  segments: [],
  sentences: [],
  firstSegmentIndex: [],
};

/**
 * Regroup `next` reusing as much of `cache` as is provably identical.
 *
 * Ordinary updates match a full regroup. Legacy boundary migration also
 * preserves previously witnessed display containers in the cache, so late
 * receipts do not make live paragraphs jump. That view history is not persisted
 * and may differ after reload; current text and speaker ownership remain exact.
 */
export function regroupIncrementally(
  cache: GroupingCache,
  next: TranscriptSegment[]
): GroupingCache {
  if (cache.segments === next) return cache;

  if (next.some((row) => row.presentation != null)) {
    return regroupPresentation(cache, next);
  }
  const legacyView = legacyBoundaryPresentation(cache, next);
  if (legacyView) {
    const grouped = groupIntoSentencesWithSpans(legacyView.rows);
    const oldById = new Map(cache.sentences.map((sentence) => [sentence.id, sentence]));
    const result: GroupingCache = {
      segments: next,
      sentences: grouped.sentences.map((sentence) => {
        const previous = oldById.get(sentence.id);
        return previous && samePresentationSentence(previous, sentence) ? previous : sentence;
      }),
      firstSegmentIndex: grouped.firstSegmentIndex,
    };
    legacyView.remember(result);
    return result;
  }
  const prev = cache.segments;
  let common = 0;
  const minLen = Math.min(prev.length, next.length);
  while (common < minLen && prev[common] === next[common]) common++;

  // One path, deliberately. An earlier version special-cased appending and got
  // the bookkeeping wrong in a way that duplicated the prefix — appending is
  // just "the change is at the end", and treating it as such is both correct by
  // construction and nearly as cheap, because the only sentence rebuilt is the
  // one the new segments join.
  //
  // Keep every sentence that started strictly before the change, minus the last
  // one: that sentence may swallow the changed segment, and a heal can also
  // merge it into its predecessor, so it has to be rebuilt too.
  let keep = 0;
  while (keep < cache.firstSegmentIndex.length) {
    const startsAt = cache.firstSegmentIndex[keep];
    if (startsAt === undefined || startsAt >= common) break;
    keep++;
  }
  if (keep > 0) keep--;

  // Source-specific display fragments can share backend membership. Rebuild
  // that membership from its beginning so fragment IDs match a full reload.
  while (keep > 0) {
    const start = cache.firstSegmentIndex[keep] ?? common;
    const key = backendTurnKey(next[start]);
    if (key === null || backendTurnKey(cache.sentences[keep - 1]) !== key) break;
    keep--;
  }

  const resumeAt = keep > 0 ? (cache.firstSegmentIndex[keep] ?? 0) : 0;
  // Carry the breaks that are already on screen into the rebuild, translated
  // into the slice's coordinates. This is what makes a row survive attribution
  // arriving late enough to have merged it away (LUM-0202) — and it has to be
  // done here, at the resume point, because that is exactly the region being
  // rewritten while the reader is looking at it.
  const establishedBreaks = new Set<number>();
  for (let sentenceIndex = 0; sentenceIndex < cache.firstSegmentIndex.length; sentenceIndex++) {
    const startsAt = cache.firstSegmentIndex[sentenceIndex];
    const sentence = cache.sentences[sentenceIndex];
    if (
      startsAt !== undefined &&
      startsAt >= resumeAt &&
      startsAt < next.length &&
      backendTurnKey(sentence) === null
    ) {
      establishedBreaks.add(startsAt - resumeAt);
    }
  }
  // The last speaker the engine named before the resume point, handed across the
  // slice edge.
  //
  // `groupIntoSentencesWithSpans` resolves a hole in attribution from what the
  // engine said on *both* sides of it, and a slice starting at a hole has thrown
  // the left side away — so the same meeting resolved whole and resolved from
  // here disagreed about who a hole belongs to. Measured against the real
  // modules: `[spk-a "Alpha talk."][null "hole"][spk-a "more alpha."]` resolves
  // to `spk-a` throughout when grouped whole and to `null, spk-a` from
  // `.slice(1)`.
  //
  // The raw field, not the kept row's `speakerId`, because that is what the
  // whole-array pass would have carried into this index: the pre-pass's
  // left-hand state is the last *named* segment, and a resolved hole never
  // becomes one. Reading it off the kept sentence instead would seed a row's
  // display name, which is a different value whenever a row starts at a hole.
  let speakerBefore: string | null = null;
  if (next.every((segment) => backendTurnKey(segment) === null)) {
    for (let index = resumeAt - 1; index >= 0; index--) {
      if (sourceAttributionKind(next[index]) !== null) break;
      const named = next[index]?.speaker_id ?? next[index]?.speakerId ?? null;
      if (named !== null) {
        speakerBefore = named;
        break;
      }
    }
  }
  const regrouped = groupIntoSentencesWithSpans(
    next.slice(resumeAt),
    establishedBreaks,
    undefined,
    speakerBefore
  );
  if (keep === 0) {
    return {
      segments: next,
      sentences: regrouped.sentences,
      firstSegmentIndex: regrouped.firstSegmentIndex,
    };
  }
  return {
    segments: next,
    sentences: [...cache.sentences.slice(0, keep), ...regrouped.sentences],
    firstSegmentIndex: [
      ...cache.firstSegmentIndex.slice(0, keep),
      ...regrouped.firstSegmentIndex.map((index) => index + resumeAt),
    ],
  };
}

interface PresentationIndex {
  sourceTurns: Map<string, string>;
  turnKeys: Set<string>;
  maxOrder: number;
}
const presentationIndexes = new WeakMap<GroupingCache, PresentationIndex>();

function samePresentationSentence(a: Sentence, b: Sentence): boolean {
  return (
    a.id === b.id &&
    a.text === b.text &&
    a.turnKey === b.turnKey &&
    a.displayKey === b.displayKey &&
    a.speakerId === b.speakerId &&
    a.startMs === b.startMs &&
    a.endMs === b.endMs &&
    a.isComplete === b.isComplete &&
    a.speakerUpdatedAt === b.speakerUpdatedAt &&
    a.speakerUpdateReason === b.speakerUpdateReason &&
    JSON.stringify(a.ownershipSpans) === JSON.stringify(b.ownershipSpans)
  );
}

function regroupPresentation(cache: GroupingCache, next: TranscriptSegment[]): GroupingCache {
  const index = presentationIndexes.get(cache);
  const previous = cache.segments;
  let append = Boolean(index) && next.length > previous.length;
  for (let i = 0; append && i < previous.length; i++) append = previous[i] === next[i];
  const added = append ? next.slice(previous.length) : [];
  const last = cache.sentences.at(-1);
  let resumesLast = false;
  if (append && index) {
    for (const row of added) {
      const p = normalizePresentation(row.presentation, row.text);
      if (
        !p ||
        (index.sourceTurns.has(p.source_id) && index.sourceTurns.get(p.source_id) !== p.turn_key) ||
        (index.turnKeys.has(p.turn_key) && p.turn_key !== last?.turnKey) ||
        (!index.sourceTurns.has(p.source_id) && p.source_order <= index.maxOrder)
      ) {
        append = false;
        break;
      }
      if (p.turn_key === last?.turnKey) resumesLast = true;
    }
  }
  if (append && resumesLast) {
    const start = cache.firstSegmentIndex.at(-1) ?? 0;
    if (previous.slice(start).some((row) => row.presentation?.turn_key !== last?.turnKey))
      append = false;
  }
  const keep = append ? cache.sentences.length - (resumesLast ? 1 : 0) : 0;
  const resumeAt = append
    ? resumesLast
      ? (cache.firstSegmentIndex.at(-1) ?? 0)
      : previous.length
    : 0;
  const grouped = groupIntoSentencesWithSpans(next.slice(resumeAt));
  const oldById = new Map(cache.sentences.map((sentence) => [sentence.id, sentence]));
  const rebuilt = grouped.sentences.map((sentence) => {
    const previousSentence = oldById.get(sentence.id);
    return previousSentence && samePresentationSentence(previousSentence, sentence)
      ? previousSentence
      : sentence;
  });
  const result: GroupingCache = {
    segments: next,
    sentences: [...cache.sentences.slice(0, keep), ...rebuilt],
    firstSegmentIndex: [
      ...cache.firstSegmentIndex.slice(0, keep),
      ...grouped.firstSegmentIndex.map((i) => i + resumeAt),
    ],
  };
  const sourceTurns = append && index ? new Map(index.sourceTurns) : new Map<string, string>();
  const turnKeys = append && index ? new Set(index.turnKeys) : new Set<string>();
  for (const row of append ? added : next) {
    const p = normalizePresentation(row.presentation, row.text);
    if (p) {
      sourceTurns.set(p.source_id, p.turn_key);
      turnKeys.add(p.turn_key);
    }
  }
  if (result.sentences.every((sentence) => sentence.ownershipSpans)) {
    let maxOrder = append && index ? index.maxOrder : 0;
    for (const row of append ? added : next)
      maxOrder = Math.max(maxOrder, row.presentation?.source_order ?? 0);
    presentationIndexes.set(result, { sourceTurns, turnKeys, maxOrder });
  }
  return result;
}
