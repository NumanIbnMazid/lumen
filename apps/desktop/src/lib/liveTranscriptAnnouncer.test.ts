import { describe, expect, it } from 'vitest';
import {
  INITIAL_LIVE_ANNOUNCER_STATE,
  LIVE_ANNOUNCE_MILESTONES_MS,
  type LiveAnnouncerState,
  liveTranscriptStatusLabel,
  nextLiveTranscriptAnnouncement,
} from './liveTranscriptAnnouncer.js';

const T0 = 1_700_000_000_000;

function run(
  steps: Array<{
    isLive: boolean;
    hasEvidence: boolean;
    rowCount: number;
    charCount?: number;
    nowMs: number;
  }>,
  start: LiveAnnouncerState = INITIAL_LIVE_ANNOUNCER_STATE
): { messages: string[]; state: LiveAnnouncerState } {
  let state = start;
  const messages: string[] = [];
  for (const step of steps) {
    const out = nextLiveTranscriptAnnouncement(step, state);
    state = out.state;
    if (out.message != null) messages.push(out.message);
  }
  return { messages, state };
}

describe('nextLiveTranscriptAnnouncement', () => {
  it('says nothing while recording has produced no evidence yet', () => {
    // Announcing at t=0 would announce an intention without transcript evidence.
    const { messages } = run([
      { isLive: true, hasEvidence: false, rowCount: 0, nowMs: T0 },
      { isLive: true, hasEvidence: false, rowCount: 0, nowMs: T0 + 5_000 },
      { isLive: true, hasEvidence: false, rowCount: 0, nowMs: T0 + 60_000 },
    ]);
    expect(messages).toEqual([]);
  });

  it('announces exactly once on the first evidence, and not again', () => {
    const { messages } = run([
      { isLive: true, hasEvidence: false, rowCount: 0, nowMs: T0 },
      { isLive: true, hasEvidence: true, rowCount: 1, nowMs: T0 + 5_000 },
      { isLive: true, hasEvidence: true, rowCount: 2, nowMs: T0 + 6_000 },
      { isLive: true, hasEvidence: true, rowCount: 3, nowMs: T0 + 7_000 },
    ]);
    expect(messages).toEqual(['Live transcript started.']);
  });

  it('does not announce per row — the worst measured minute costs one announcement', () => {
    // This is the whole point of the module. Replays the corpus worst case:
    // 145 commits inside a single 60 s window, at the measured p50 gap of 380 ms.
    // A container-level aria-live would speak 145 times here.
    const steps = [{ isLive: true, hasEvidence: true, rowCount: 1, nowMs: T0 }];
    for (let i = 2; i <= 145; i += 1) {
      steps.push({ isLive: true, hasEvidence: true, rowCount: i, nowMs: T0 + i * 380 });
    }
    expect(steps[steps.length - 1]?.nowMs).toBeLessThan(T0 + 60_000);
    const { messages } = run(steps);
    expect(messages).toEqual(['Live transcript started.']);
  });

  it('emits a bounded backing-off progress line, not a periodic heartbeat', () => {
    const steps = [{ isLive: true, hasEvidence: true, rowCount: 1, nowMs: T0 }];
    // Sample at 1 Hz for an hour, the way a render loop would.
    for (let s = 1; s <= 3_600; s += 1) {
      steps.push({
        isLive: true,
        hasEvidence: true,
        rowCount: 1 + Math.floor(s / 10),
        nowMs: T0 + s * 1_000,
      });
    }
    const { messages } = run(steps);
    expect(messages[0]).toBe('Live transcript started.');
    // One per milestone, and nothing else: a 30 s heartbeat would be 120 here.
    expect(messages).toHaveLength(1 + LIVE_ANNOUNCE_MILESTONES_MS.length);
    expect(messages.slice(1)).toEqual([
      'Live transcript, 7 lines.',
      'Live transcript, 31 lines.',
      'Live transcript, 91 lines.',
      'Live transcript, 181 lines.',
      'Live transcript, 361 lines.',
    ]);
  });

  it('keeps reporting one growing row as progress, not as a stall', () => {
    // LUM-0207 made one person holding the floor one row however long, so the
    // row count of a lecture, a dictation or a long presentation never leaves
    // 1. Replays the measured 60-minute single-speaker stream: one row, 58,015
    // characters at the end. Judged on rows alone this announces "no new lines
    // in the last 4 minutes" and three more like it while somebody is talking.
    const totalChars = 58_015;
    const steps = [{ isLive: true, hasEvidence: true, rowCount: 1, charCount: 0, nowMs: T0 }];
    for (let s = 1; s <= 3_600; s += 1) {
      steps.push({
        isLive: true,
        hasEvidence: true,
        rowCount: 1,
        charCount: Math.round((totalChars * s) / 3_600),
        nowMs: T0 + s * 1_000,
      });
    }
    const { messages } = run(steps);
    expect(messages[0]).toBe('Live transcript started.');
    expect(messages.slice(1)).toEqual([
      'Live transcript, 1 line.',
      'Live transcript, 1 line.',
      'Live transcript, 1 line.',
      'Live transcript, 1 line.',
      'Live transcript, 1 line.',
    ]);
  });

  it('reports a stalled transcript as a fact rather than implying progress', () => {
    // The character count is frozen too, so this is a real absence of transcript
    // rather than one unbroken turn: both signals have to be still to say so.
    const steps = [{ isLive: true, hasEvidence: true, rowCount: 4, charCount: 812, nowMs: T0 }];
    for (let s = 1; s <= 70; s += 1) {
      steps.push({
        isLive: true,
        hasEvidence: true,
        rowCount: 4,
        charCount: 812,
        nowMs: T0 + s * 1_000,
      });
    }
    const { messages } = run(steps);
    expect(messages).toEqual([
      'Live transcript started.',
      'Live transcript: no new lines in the last 1 minute.',
    ]);
  });

  it('never claims the capture stream is healthy', () => {
    const steps = [{ isLive: true, hasEvidence: true, rowCount: 1, nowMs: T0 }];
    for (let s = 1; s <= 3_600; s += 1) {
      steps.push({ isLive: true, hasEvidence: true, rowCount: s, nowMs: T0 + s * 1_000 });
    }
    const { messages } = run(steps);
    for (const m of messages) {
      // "Listening", "Live captions", "connected", "recording" would all be
      // claims this module has no input to support.
      expect(m.toLowerCase()).not.toMatch(/listening|connect|healthy|working|captur/);
    }
  });

  it('never names a speaker (LUM-0161: short-row attribution is 0-20% correct)', () => {
    const steps = [{ isLive: true, hasEvidence: true, rowCount: 1, nowMs: T0 }];
    for (let s = 1; s <= 1_200; s += 1) {
      steps.push({ isLive: true, hasEvidence: true, rowCount: s, nowMs: T0 + s * 1_000 });
    }
    const { messages } = run(steps);
    for (const m of messages) expect(m.toLowerCase()).not.toContain('speaker');
  });

  it('announces the end of capture once, with a count', () => {
    const { messages } = run([
      { isLive: true, hasEvidence: true, rowCount: 1, nowMs: T0 },
      { isLive: true, hasEvidence: true, rowCount: 12, nowMs: T0 + 30_000 },
      { isLive: false, hasEvidence: true, rowCount: 12, nowMs: T0 + 31_000 },
      { isLive: false, hasEvidence: true, rowCount: 12, nowMs: T0 + 32_000 },
      { isLive: false, hasEvidence: true, rowCount: 12, nowMs: T0 + 60_000 },
    ]);
    expect(messages).toEqual(['Live transcript started.', 'Live transcript ended. 12 lines.']);
  });

  it('says nothing at all on an archived session that was never live', () => {
    const { messages } = run([
      { isLive: false, hasEvidence: true, rowCount: 340, nowMs: T0 },
      { isLive: false, hasEvidence: true, rowCount: 340, nowMs: T0 + 1_000 },
    ]);
    expect(messages).toEqual([]);
  });

  it('resets so a second recording in the same mounted view announces again', () => {
    const first = run([
      { isLive: true, hasEvidence: true, rowCount: 1, nowMs: T0 },
      { isLive: false, hasEvidence: true, rowCount: 5, nowMs: T0 + 10_000 },
      { isLive: false, hasEvidence: true, rowCount: 5, nowMs: T0 + 11_000 },
    ]);
    expect(first.messages).toEqual(['Live transcript started.', 'Live transcript ended. 5 lines.']);
    const second = run(
      [{ isLive: true, hasEvidence: true, rowCount: 1, nowMs: T0 + 20_000 }],
      first.state
    );
    expect(second.messages).toEqual(['Live transcript started.']);
  });

  it('uses singular wording for one line', () => {
    const { messages } = run([
      { isLive: true, hasEvidence: true, rowCount: 1, nowMs: T0 },
      { isLive: false, hasEvidence: true, rowCount: 1, nowMs: T0 + 1_000 },
    ]);
    expect(messages[1]).toBe('Live transcript ended. 1 line.');
  });

  it('caps repeats at one an hour past the last fixed milestone', () => {
    const steps = [{ isLive: true, hasEvidence: true, rowCount: 1, nowMs: T0 }];
    // 3 hours at 1 Hz.
    for (let s = 1; s <= 10_800; s += 1) {
      steps.push({ isLive: true, hasEvidence: true, rowCount: 1 + s, nowMs: T0 + s * 1_000 });
    }
    const { messages } = run(steps);
    // 5 fixed milestones + 2 hourly repeats + the start line. A 30 s heartbeat
    // would be 360 announcements over the same window.
    expect(messages).toHaveLength(1 + LIVE_ANNOUNCE_MILESTONES_MS.length + 2);
  });
});

describe('liveTranscriptStatusLabel', () => {
  it('is queryable rather than announced, and reads as a sentence', () => {
    expect(liveTranscriptStatusLabel(0, true)).toBe('Live transcript, no lines yet');
    expect(liveTranscriptStatusLabel(1, true)).toBe('Live transcript, 1 line');
    expect(liveTranscriptStatusLabel(24, true)).toBe('Live transcript, 24 lines');
  });

  it('drops the live framing on an archived session', () => {
    expect(liveTranscriptStatusLabel(24, false)).toBe('24 lines');
    expect(liveTranscriptStatusLabel(1, false)).toBe('1 line');
  });
});
