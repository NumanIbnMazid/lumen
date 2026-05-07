import type { TranscriptSegment } from '../hooks/useTranscript.js';

export interface Sentence {
  /** First segment's id — stable React key. */
  id: string;
  speakerId: string | null;
  startMs: number;
  endMs: number;
  text: string;
  speakerUpdatedAt: number | null;
  speakerUpdateReason: string | null;
  /** True once the sentence ended on . ! or ? — useful for fade/typing UI. */
  isComplete: boolean;
}

const SENTENCE_END = /[.!?](?:["'”’])?\s*$/;

/**
 * Group raw whisper chunks into spoken sentences.
 *
 * A new sentence starts when:
 *   1. the previous one already ended (. ! ?), OR
 *   2. the speaker changed.
 *
 * The function preserves the order and timestamps of the input segments;
 * each sentence's id is its first segment's id so React keys stay stable
 * even as later chunks are appended.
 */
export function groupIntoSentences(segments: TranscriptSegment[]): Sentence[] {
  const sentences: Sentence[] = [];
  let current: Sentence | null = null;

  for (const seg of segments) {
    const text = seg.text.trim();
    if (!text) continue;
    const speakerId = seg.speaker_id ?? null;

    const shouldStartNew = !current || current.speakerId !== speakerId || current.isComplete;

    if (shouldStartNew) {
      current = {
        id: seg.id,
        speakerId,
        startMs: seg.start_ms,
        endMs: seg.end_ms,
        text,
        speakerUpdatedAt: seg.speaker_updated_at ?? null,
        speakerUpdateReason: seg.speaker_update_reason ?? null,
        isComplete: SENTENCE_END.test(text),
      };
      sentences.push(current);
    } else {
      // current is non-null here because shouldStartNew is false.
      const c = current as Sentence;
      const sep = /[.,!?:;]$/.test(c.text) ? ' ' : ' ';
      c.text = `${c.text}${sep}${text}`;
      c.endMs = seg.end_ms;
      const segUpdatedAt = seg.speaker_updated_at ?? null;
      if (segUpdatedAt && (!c.speakerUpdatedAt || segUpdatedAt >= c.speakerUpdatedAt)) {
        c.speakerUpdatedAt = segUpdatedAt;
        c.speakerUpdateReason = seg.speaker_update_reason ?? c.speakerUpdateReason;
      }
      c.isComplete = SENTENCE_END.test(text);
    }
  }

  return sentences;
}

/**
 * Stable color palette for live speakers. Index by the position of the
 * speaker's id in the list of seen speakers, so the first speaker is always
 * indigo, the second emerald, etc. (deterministic across renders).
 */
const SPEAKER_PALETTE = [
  { text: 'text-indigo-200', dot: 'bg-indigo-400', label: 'text-indigo-300' },
  { text: 'text-emerald-200', dot: 'bg-emerald-400', label: 'text-emerald-300' },
  { text: 'text-amber-200', dot: 'bg-amber-400', label: 'text-amber-300' },
  { text: 'text-fuchsia-200', dot: 'bg-fuchsia-400', label: 'text-fuchsia-300' },
  { text: 'text-sky-200', dot: 'bg-sky-400', label: 'text-sky-300' },
  { text: 'text-rose-200', dot: 'bg-rose-400', label: 'text-rose-300' },
] as const;

const NEUTRAL = { text: 'text-white/85', dot: 'bg-white/40', label: 'text-white/50' };

export function speakerColor(
  speakerId: string | null,
  speakerOrder: string[]
): { text: string; dot: string; label: string } {
  if (!speakerId) return NEUTRAL;
  const idxFromOrder = speakerOrder.indexOf(speakerId);
  const idx =
    idxFromOrder >= 0
      ? idxFromOrder
      : Array.from(speakerId).reduce((acc, ch) => acc + ch.charCodeAt(0), 0);
  return SPEAKER_PALETTE[idx % SPEAKER_PALETTE.length] ?? NEUTRAL;
}

/** Distinct speaker ids in the order they first appear — drives palette index. */
export function speakerOrder(sentences: Sentence[]): string[] {
  const seen: string[] = [];
  for (const s of sentences) {
    if (s.speakerId && !seen.includes(s.speakerId)) seen.push(s.speakerId);
  }
  return seen;
}
