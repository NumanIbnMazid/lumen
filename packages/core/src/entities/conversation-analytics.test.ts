import { describe, expect, it } from 'vitest';
import {
  type ConversationTurn,
  applySpeakerCorrections,
  computeConversationAnalytics,
  computeTeamRollup,
  recomputeAnalyticsAfterCorrection,
  resolveCorrectedSpeakerId,
} from './conversation-analytics.js';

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

describe('resolveCorrectedSpeakerId', () => {
  it('returns the id unchanged when there is no correction', () => {
    expect(resolveCorrectedSpeakerId('s1', {})).toBe('s1');
    expect(resolveCorrectedSpeakerId('s1', { s2: 's3' })).toBe('s1');
  });

  it('follows a chain transitively (a→b, b→c ⇒ a→c)', () => {
    expect(resolveCorrectedSpeakerId('a', { a: 'b', b: 'c' })).toBe('c');
  });

  it('ignores identity and empty targets', () => {
    expect(resolveCorrectedSpeakerId('a', { a: 'a' })).toBe('a');
    expect(resolveCorrectedSpeakerId('a', { a: '' })).toBe('a');
    expect(resolveCorrectedSpeakerId('', { '': 'x' })).toBe('');
  });

  it('collapses a cycle deterministically to the smallest member (no infinite loop)', () => {
    expect(resolveCorrectedSpeakerId('a', { a: 'b', b: 'a' })).toBe('a');
    expect(resolveCorrectedSpeakerId('b', { a: 'b', b: 'a' })).toBe('a');
    expect(resolveCorrectedSpeakerId('z', { z: 'y', y: 'x', x: 'z' })).toBe('x');
  });
});

describe('recomputeAnalyticsAfterCorrection', () => {
  it('merges two clusters that are the same person: talk-time and share update', () => {
    const turns = [
      turn('spk_1', 0, 3000, 'intro'),
      turn('spk_2', 3000, 4000, 'more from the same person'),
    ];
    const before = computeConversationAnalytics(turns);
    expect(before.speakerCount).toBe(2);

    // Correction: spk_2 is really spk_1.
    const after = recomputeAnalyticsAfterCorrection(turns, { spk_2: 'spk_1' });
    expect(after.speakerCount).toBe(1);
    expect(after.speakers[0]?.speakerId).toBe('spk_1');
    expect(after.speakers[0]?.talkTimeMs).toBe(4000);
    expect(after.speakers[0]?.talkTimeShare).toBe(1);
  });

  it('after merging, consecutive turns become one monologue and the interruption disappears', () => {
    // Two "speakers" overlapping — one interruption — that are actually one person.
    const turns = [
      turn('a', 0, 5000, 'a long point'),
      turn('b', 3000, 6000, 'same person continuing'),
    ];
    expect(computeConversationAnalytics(turns).interruptionCount).toBe(1);

    const after = recomputeAnalyticsAfterCorrection(turns, { b: 'a' });
    expect(after.interruptionCount).toBe(0);
    // Merged span is 0..6000 (overlapping consecutive same-speaker turns).
    expect(after.speakers[0]?.longestMonologueMs).toBe(6000);
  });

  it('is a no-op for identity / unknown-speaker corrections', () => {
    const turns = [turn('s1', 0, 1000), turn('s2', 1000, 2000)];
    const before = computeConversationAnalytics(turns);
    expect(recomputeAnalyticsAfterCorrection(turns, {})).toEqual(before);
    expect(recomputeAnalyticsAfterCorrection(turns, { s1: 's1' })).toEqual(before);
    expect(recomputeAnalyticsAfterCorrection(turns, { ghost: 's1' })).toEqual(before);
  });

  it('keeps talk-time shares summing to <= 1 after a correction', () => {
    const turns = [turn('a', 0, 1000), turn('b', 1000, 2000), turn('c', 2000, 5000)];
    const after = recomputeAnalyticsAfterCorrection(turns, { b: 'a', c: 'a' });
    const shareSum = after.speakers.reduce((acc, s) => acc + s.talkTimeShare, 0);
    expect(shareSum).toBeLessThanOrEqual(1 + 1e-9);
    expect(after.speakerCount).toBe(1);
  });
});

describe('applySpeakerCorrections', () => {
  it('re-attributes turns and preserves object identity for unchanged turns', () => {
    const t1 = turn('s1', 0, 1000);
    const t2 = turn('s2', 1000, 2000);
    const out = applySpeakerCorrections([t1, t2], { s2: 's1' });
    expect(out[0]).toBe(t1); // unchanged → same reference
    expect(out[1]).not.toBe(t2); // changed → cloned
    expect(out[1]?.speakerId).toBe('s1');
    expect(out[1]?.startMs).toBe(1000);
  });
});

describe('computeTeamRollup', () => {
  it('returns all-zero metrics for no meetings', () => {
    expect(computeTeamRollup([])).toEqual({
      meetingCount: 0,
      totalTalkTimeMs: 0,
      speakerCount: 0,
      speakers: [],
    });
  });

  it('sums a speaker talk-time across meetings and counts distinct meetings', () => {
    const rollup = computeTeamRollup([
      { meetingId: 'm1', turns: [turn('alice', 0, 3000), turn('bob', 3000, 4000)] },
      { meetingId: 'm2', turns: [turn('alice', 0, 1000)] },
    ]);
    expect(rollup.meetingCount).toBe(2);
    expect(rollup.totalTalkTimeMs).toBe(5000);
    const alice = rollup.speakers.find((s) => s.speakerId === 'alice');
    expect(alice?.talkTimeMs).toBe(4000);
    expect(alice?.meetingCount).toBe(2);
    expect(alice?.talkTimeShare).toBeCloseTo(0.8, 6);
    const bob = rollup.speakers.find((s) => s.speakerId === 'bob');
    expect(bob?.meetingCount).toBe(1);
    expect(bob?.talkTimeShare).toBeCloseTo(0.2, 6);
  });

  it('sorts speakers by total talk time desc, then id asc', () => {
    const rollup = computeTeamRollup([
      { meetingId: 'm1', turns: [turn('zoe', 0, 1000), turn('amy', 1000, 2000)] },
      { meetingId: 'm2', turns: [turn('bob', 0, 5000)] },
    ]);
    expect(rollup.speakers.map((s) => s.speakerId)).toEqual(['bob', 'amy', 'zoe']);
  });

  it('takes the max single-meeting monologue, not the sum, and sums questions', () => {
    const rollup = computeTeamRollup([
      { meetingId: 'm1', turns: [turn('alice', 0, 2000, 'ok? sure?')] },
      { meetingId: 'm2', turns: [turn('alice', 0, 9000, 'a long stretch')] },
    ]);
    const alice = rollup.speakers.find((s) => s.speakerId === 'alice');
    expect(alice?.longestMonologueMs).toBe(9000);
    expect(alice?.questionCount).toBe(2);
  });

  it('does not count a meeting with no attributed talk toward meetingCount', () => {
    const rollup = computeTeamRollup([
      { meetingId: 'm1', turns: [turn('alice', 0, 1000)] },
      { meetingId: 'empty', turns: [] },
      { meetingId: 'unattributed', turns: [turn('', 0, 5000, 'no speaker')] },
    ]);
    expect(rollup.meetingCount).toBe(1);
    expect(rollup.speakerCount).toBe(1);
  });

  it('keeps team talk-time shares summing to <= 1', () => {
    const rollup = computeTeamRollup([
      { meetingId: 'm1', turns: [turn('a', 0, 1000), turn('b', 1000, 3000)] },
      { meetingId: 'm2', turns: [turn('c', 0, 2000), turn('a', 2000, 6000)] },
    ]);
    const shareSum = rollup.speakers.reduce((acc, s) => acc + s.talkTimeShare, 0);
    expect(shareSum).toBeCloseTo(1, 6);
    expect(shareSum).toBeLessThanOrEqual(1 + 1e-9);
  });
});
