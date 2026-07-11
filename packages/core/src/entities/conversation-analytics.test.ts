import { describe, expect, it } from 'vitest';
import { type ConversationTurn, computeConversationAnalytics } from './conversation-analytics.js';

const turn = (speakerId: string, startMs: number, endMs: number, text = ''): ConversationTurn => ({
  speakerId,
  startMs,
  endMs,
  text,
});

describe('computeConversationAnalytics', () => {
  it('returns all-zero metrics for an empty meeting', () => {
    const a = computeConversationAnalytics([]);
    expect(a).toEqual({
      totalTalkTimeMs: 0,
      speakerCount: 0,
      speakers: [],
      interruptionCount: 0,
    });
  });

  it('gives a single speaker 100% share and no interruptions', () => {
    const a = computeConversationAnalytics([
      turn('s1', 0, 1000, 'hello there'),
      turn('s1', 1000, 3000, 'more words here now'),
    ]);
    expect(a.speakerCount).toBe(1);
    expect(a.totalTalkTimeMs).toBe(3000);
    expect(a.interruptionCount).toBe(0);
    const s = a.speakers[0];
    expect(s?.talkTimeMs).toBe(3000);
    expect(s?.talkTimeShare).toBe(1);
    expect(s?.turnCount).toBe(2);
    // Two consecutive same-speaker turns merge into one 0..3000 monologue.
    expect(s?.longestMonologueMs).toBe(3000);
    expect(s?.wordCount).toBe(6);
  });

  it('splits talk-time share across two non-overlapping speakers', () => {
    const a = computeConversationAnalytics([
      turn('host', 0, 3000, 'intro'),
      turn('guest', 3000, 4000, 'reply'),
    ]);
    expect(a.totalTalkTimeMs).toBe(4000);
    expect(a.interruptionCount).toBe(0);
    // Sorted by talk time desc → host first.
    expect(a.speakers.map((s) => s.speakerId)).toEqual(['host', 'guest']);
    expect(a.speakers[0]?.talkTimeShare).toBeCloseTo(0.75, 6);
    expect(a.speakers[1]?.talkTimeShare).toBeCloseTo(0.25, 6);
  });

  it('counts an interruption when a different speaker starts before the prior turn ends', () => {
    const a = computeConversationAnalytics([
      turn('host', 0, 5000, 'a long point'),
      turn('guest', 3000, 6000, 'cutting in'),
    ]);
    expect(a.interruptionCount).toBe(1);
    const guest = a.speakers.find((s) => s.speakerId === 'guest');
    expect(guest?.interruptionsMade).toBe(1);
    // Overlap: total talk time is the SUM (5000 + 3000), not wall-clock 6000.
    expect(a.totalTalkTimeMs).toBe(8000);
  });

  it('does not count a same-speaker overlap as an interruption', () => {
    const a = computeConversationAnalytics([turn('s1', 0, 5000), turn('s1', 3000, 6000)]);
    expect(a.interruptionCount).toBe(0);
  });

  it('counts questions by "?" across a speaker turns', () => {
    const a = computeConversationAnalytics([
      turn('s1', 0, 1000, 'Are you there? Really?'),
      turn('s1', 1000, 2000, 'no questions here.'),
    ]);
    expect(a.speakers[0]?.questionCount).toBe(2);
  });

  it('takes the longest continuous monologue, not a single turn', () => {
    // host speaks 0-2000 then 2000-9000 (merged 0..9000), guest interjects, host again.
    const a = computeConversationAnalytics([
      turn('host', 0, 2000),
      turn('host', 2000, 9000),
      turn('guest', 9000, 9500),
      turn('host', 9500, 10000),
    ]);
    const host = a.speakers.find((s) => s.speakerId === 'host');
    expect(host?.longestMonologueMs).toBe(9000);
  });

  it('sorts unsorted input by start time before computing', () => {
    const a = computeConversationAnalytics([
      turn('guest', 3000, 6000, 'cutting in'),
      turn('host', 0, 5000, 'a long point'),
    ]);
    // Same as the ordered interruption case.
    expect(a.interruptionCount).toBe(1);
  });

  it('treats degenerate turns (endMs <= startMs) as zero duration', () => {
    const a = computeConversationAnalytics([
      turn('s1', 1000, 1000),
      turn('s1', 2000, 1500),
      turn('s2', 0, 4000),
    ]);
    const s1 = a.speakers.find((s) => s.speakerId === 's1');
    expect(s1?.talkTimeMs).toBe(0);
    expect(a.totalTalkTimeMs).toBe(4000);
  });

  it('drops turns with an empty speakerId', () => {
    const a = computeConversationAnalytics([
      turn('', 0, 5000, 'unattributed'),
      turn('s1', 5000, 6000, 'real'),
    ]);
    expect(a.speakerCount).toBe(1);
    expect(a.speakers[0]?.speakerId).toBe('s1');
  });
});
