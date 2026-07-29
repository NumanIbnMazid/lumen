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
 * When the terminal-visible speaker projection is supplied, internal
 * provisional IDs are dropped by the same rule instead of being promoted into
 * distinct people by analytics. Keeps all metric logic in the tested domain
 * package — this only reshapes.
 */
export function deriveConversationAnalytics(
  segments: readonly TranscriptSegment[],
  terminalVisibleSpeakerIds?: ReadonlySet<string>
): ConversationAnalytics {
  const turns: ConversationTurn[] = segments.map((s) => {
    const attributedSpeakerId = s.speaker_id ?? s.speakerId ?? '';
    const speakerId =
      terminalVisibleSpeakerIds && !terminalVisibleSpeakerIds.has(attributedSpeakerId)
        ? ''
        : attributedSpeakerId;
    return {
      speakerId,
      startMs: Number(s.start_ms ?? s.startMs ?? 0),
      endMs: Number(s.end_ms ?? s.endMs ?? 0),
      text: s.text ?? '',
    };
  });
  return computeConversationAnalytics(turns);
}
