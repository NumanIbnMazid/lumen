import {
  type ConversationAnalytics,
  type ConversationTurn,
  computeConversationAnalytics,
} from '@lumen/core';
import type { TranscriptSegment } from '../hooks/useTranscript.js';

/**
 * Bridge the desktop transcript (`TranscriptSegment[]`, snake- or camel-case
 * wire fields) to the pure `@lumen/core` analytics (LUM-0052). Segments with no
 * speaker attribution map to an empty `speakerId` and are dropped by the core.
 * Keeps all metric logic in the tested domain package — this only reshapes.
 */
export function deriveConversationAnalytics(
  segments: readonly TranscriptSegment[]
): ConversationAnalytics {
  const turns: ConversationTurn[] = segments.map((s) => ({
    speakerId: s.speaker_id ?? s.speakerId ?? '',
    startMs: Number(s.start_ms ?? s.startMs ?? 0),
    endMs: Number(s.end_ms ?? s.endMs ?? 0),
    text: s.text ?? '',
  }));
  return computeConversationAnalytics(turns);
}
