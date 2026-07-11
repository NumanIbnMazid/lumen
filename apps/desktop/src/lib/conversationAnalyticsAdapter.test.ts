import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { deriveConversationAnalytics } from './conversationAnalyticsAdapter.js';

const seg = (over: Partial<TranscriptSegment>): TranscriptSegment =>
  ({ id: 's', start_ms: 0, end_ms: 0, text: '', ...over }) as TranscriptSegment;

describe('deriveConversationAnalytics', () => {
  it('maps snake_case wire fields to talk-time analytics', () => {
    const a = deriveConversationAnalytics([
      seg({ speaker_id: 'host', start_ms: 0, end_ms: 3000, text: 'intro' }),
      seg({ speaker_id: 'guest', start_ms: 3000, end_ms: 4000, text: 'ok?' }),
    ]);
    expect(a.totalTalkTimeMs).toBe(4000);
    expect(a.speakers.map((s) => s.speakerId)).toEqual(['host', 'guest']);
    expect(a.speakers[0]?.talkTimeShare).toBeCloseTo(0.75, 6);
    const guest = a.speakers.find((s) => s.speakerId === 'guest');
    expect(guest?.questionCount).toBe(1);
  });

  it('falls back to camelCase speakerId when speaker_id is absent', () => {
    const a = deriveConversationAnalytics([
      seg({ speakerId: 'a', start_ms: 0, end_ms: 2000, text: 'hi' }),
    ]);
    expect(a.totalTalkTimeMs).toBe(2000);
    expect(a.speakers[0]?.speakerId).toBe('a');
  });

  it('drops segments with no speaker attribution', () => {
    const a = deriveConversationAnalytics([
      seg({ speaker_id: null, start_ms: 0, end_ms: 5000, text: 'unattributed' }),
      seg({ speaker_id: 's1', start_ms: 5000, end_ms: 6000, text: 'real' }),
    ]);
    expect(a.speakerCount).toBe(1);
    expect(a.speakers[0]?.speakerId).toBe('s1');
  });

  it('returns zero metrics for an empty transcript', () => {
    expect(deriveConversationAnalytics([])).toEqual({
      totalTalkTimeMs: 0,
      speakerCount: 0,
      speakers: [],
      interruptionCount: 0,
    });
  });
});
