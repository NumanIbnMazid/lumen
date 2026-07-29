import { describe, expect, it } from 'vitest';
import {
  CAPTURE_ANNOUNCE_BACKOFF_AFTER,
  CAPTURE_ANNOUNCE_BACKOFF_GAP_MS,
  CAPTURE_ANNOUNCE_MIN_GAP_MS,
  type CaptureAnnouncerInput,
  type CaptureAnnouncerState,
  INITIAL_CAPTURE_ANNOUNCER_STATE,
  nextCaptureAnnouncement,
} from './captureAnnouncer.js';
import { CAPTURE_SILENCE_HINT_MS } from './captureProgress.js';

const T0 = 1_700_000_000_000;

function run(
  steps: CaptureAnnouncerInput[],
  start: CaptureAnnouncerState = INITIAL_CAPTURE_ANNOUNCER_STATE
): { messages: string[]; assertive: boolean[]; state: CaptureAnnouncerState } {
  let state = start;
  const messages: string[] = [];
  const assertive: boolean[] = [];
  for (const step of steps) {
    const out = nextCaptureAnnouncement(step, state);
    state = out.state;
    if (out.message != null) {
      messages.push(out.message);
      assertive.push(out.assertive);
    }
  }
  return { messages, assertive, state };
}

describe('nextCaptureAnnouncement — the silence this closes', () => {
  it('announces that capture started WITHOUT waiting for transcript evidence', () => {
    // The whole defect. `liveTranscriptAnnouncer` waits for a committed row or a
    // partial; measured over 179 real sessions the median wait is 7.1 s, p90
    // 17.1 s, max 98.4 s — and when captions never arrive it never fires at all,
    // which is the run this ticket came from. Capture running is a separate,
    // backend-confirmed fact and must be announced on its own.
    const { messages } = run([{ kind: 'listening', nowMs: T0 }]);
    expect(messages).toEqual(['Recording started. Waiting for the first captions.']);
  });

  it('says nothing at all while no session is live', () => {
    const { messages, state } = run([
      { kind: 'inactive', nowMs: T0 },
      { kind: 'inactive', nowMs: T0 + 60_000 },
    ]);
    expect(messages).toEqual([]);
    expect(state).toEqual(INITIAL_CAPTURE_ANNOUNCER_STATE);
  });

  it('reports a refused stream as started-but-blocked, and interrupts for it', () => {
    // The observed run: Rust refuses at kick-off, so the FIRST state is already
    // `blocked`. Audio is recording and captions are not; both halves have to be
    // in the one sentence or the user hears a contradiction.
    const reason = 'Live captions need an active Lumen plan.';
    const { messages, assertive } = run([{ kind: 'blocked', detail: reason, nowMs: T0 }]);
    expect(messages).toEqual([`Recording started. Live captions are off. ${reason}`]);
    expect(assertive).toEqual([true]);
  });

  it('interrupts only for a refusal — every other transition is polite', () => {
    // A capture failure found after the meeting cannot be undone; an ordinary
    // "still waiting" can. Assertive on everything would be its own flood.
    const { assertive } = run([
      { kind: 'listening', nowMs: T0 },
      { kind: 'captioning', nowMs: T0 + 30_000 },
      { kind: 'inactive', nowMs: T0 + 60_000 },
    ]);
    expect(assertive).toEqual([false, false, false]);
  });

  it('announces the end of capture exactly once', () => {
    const { messages } = run([
      { kind: 'listening', nowMs: T0 },
      { kind: 'inactive', nowMs: T0 + 60_000 },
      { kind: 'inactive', nowMs: T0 + 61_000 },
    ]);
    expect(messages).toEqual([
      'Recording started. Waiting for the first captions.',
      'Recording stopped.',
    ]);
  });

  it('does not announce a stop that never had a start', () => {
    // A shell binding to an already-idle session must not claim something ended.
    const { messages } = run([{ kind: 'inactive', nowMs: T0 }]);
    expect(messages).toEqual([]);
  });
});

describe('nextCaptureAnnouncement — recovery is heard as recovery', () => {
  it('says captions resumed when a refusal clears', () => {
    const { messages } = run([
      { kind: 'blocked', detail: 'Plan inactive.', nowMs: T0 },
      { kind: 'captioning', nowMs: T0 + 30_000 },
    ]);
    expect(messages[1]).toBe('Live captions resumed. Captions are coming through.');
  });

  it('says recording resumed when a pause clears', () => {
    const { messages } = run([
      { kind: 'listening', nowMs: T0 },
      { kind: 'paused', nowMs: T0 + 30_000 },
      { kind: 'captioning', nowMs: T0 + 60_000 },
    ]);
    expect(messages).toEqual([
      'Recording started. Waiting for the first captions.',
      'Recording paused. Audio capture is on hold.',
      'Recording resumed. Captions are coming through.',
    ]);
  });

  it('never prefixes a pause or a stop with "Recording started"', () => {
    // A shell that binds mid-session to an already-paused recording would
    // otherwise announce a start that did not just happen.
    const { messages } = run([{ kind: 'paused', nowMs: T0 }]);
    expect(messages).toEqual(['Recording paused. Audio capture is on hold.']);
  });
});

describe('nextCaptureAnnouncement — the throttle', () => {
  it('is edge-triggered: a level held for a whole meeting announces once', () => {
    // `captureProgressState` is recomputed ~1 Hz (Pulse quantises elapsedMs to
    // whole seconds). A level-triggered region would speak every second for the
    // entire meeting — 2,232 times over the 37.2 min real meeting on record.
    const steps: CaptureAnnouncerInput[] = [];
    for (let i = 0; i < 600; i++) steps.push({ kind: 'listening', nowMs: T0 + i * 1_000 });
    const { messages } = run(steps);
    expect(messages).toHaveLength(1);
  });

  it('coalesces a flapping input to the latest state instead of queueing it', () => {
    // Two transitions inside the floor: the intermediate is DROPPED, not
    // replayed, and the user hears where things actually ended up. Queueing the
    // intermediates is the flooding failure in miniature.
    const { messages } = run([
      { kind: 'listening', nowMs: T0 },
      { kind: 'silent', nowMs: T0 + 500 },
      { kind: 'captioning', nowMs: T0 + 1_000 },
      { kind: 'captioning', nowMs: T0 + CAPTURE_ANNOUNCE_MIN_GAP_MS },
    ]);
    expect(messages).toEqual([
      'Recording started. Waiting for the first captions.',
      'Captions are coming through.',
    ]);
  });

  it('never suppresses a legitimate transition — the floor is under the machine`s own gap', () => {
    // The shortest gap between two real states is listening(0 s) → silent at
    // CAPTURE_SILENCE_HINT_MS = 6 s. If the floor ever rose above that, the
    // throttle would start eating truth rather than noise.
    expect(CAPTURE_ANNOUNCE_MIN_GAP_MS).toBeLessThan(CAPTURE_SILENCE_HINT_MS);
    const { messages } = run([
      { kind: 'listening', nowMs: T0 },
      { kind: 'silent', nowMs: T0 + CAPTURE_SILENCE_HINT_MS },
      { kind: 'waiting', nowMs: T0 + 20_000 },
      { kind: 'captioning', nowMs: T0 + 26_000 },
    ]);
    expect(messages).toHaveLength(4);
  });

  it('lets a refusal jump the floor, because it is the one worth interrupting for', () => {
    const { messages } = run([
      { kind: 'listening', nowMs: T0 },
      { kind: 'blocked', detail: 'Plan inactive.', nowMs: T0 + 200 },
    ]);
    expect(messages).toHaveLength(2);
    expect(messages[1]).toBe('Live captions are off. Plan inactive.');
  });

  it('backs off to 30 s once a session has produced six announcements', () => {
    // Edge-triggering plus a fixed floor is still unbounded if the *input*
    // flaps. Without the backoff this loop announces every 5 s for as long as
    // the flap lasts.
    let state = INITIAL_CAPTURE_ANNOUNCER_STATE;
    const messages: string[] = [];
    let now = T0;
    for (let i = 0; i < 40; i++) {
      const out = nextCaptureAnnouncement(
        { kind: i % 2 === 0 ? 'listening' : 'silent', nowMs: now },
        state
      );
      state = out.state;
      if (out.message != null) messages.push(out.message);
      now += CAPTURE_ANNOUNCE_MIN_GAP_MS;
    }
    // 40 flaps × 5 s = 200 s of wall clock. Six at the 5 s floor, then one per
    // 30 s: 6 + floor((200 − 25) / 30) = 11, not 40.
    expect(messages.length).toBeLessThanOrEqual(12);
    expect(messages.length).toBeGreaterThan(CAPTURE_ANNOUNCE_BACKOFF_AFTER);
    expect(CAPTURE_ANNOUNCE_BACKOFF_GAP_MS).toBeGreaterThan(CAPTURE_ANNOUNCE_MIN_GAP_MS);
  });

  it('a flapping refusal cannot bypass the ceiling through its own exemption', () => {
    let state: CaptureAnnouncerState = {
      announcedKind: 'listening',
      lastAnnouncedAtMs: T0,
      count: CAPTURE_ANNOUNCE_BACKOFF_AFTER,
      opened: true,
    };
    const messages: string[] = [];
    let now = T0;
    for (let i = 0; i <= 92; i++) {
      const out = nextCaptureAnnouncement(
        { kind: i % 2 === 0 ? 'blocked' : 'listening', detail: 'Plan inactive.', nowMs: now },
        state
      );
      state = out.state;
      if (out.message != null) messages.push(out.message);
      now += 1_000;
    }
    // 93 s of flapping at 1 Hz — 47 arrivals of `blocked`. The refusal exemption
    // bypasses the 5 s floor but not the 30 s ceiling, so the user hears 3 of
    // them: ~1.9/min, the documented post-backoff rate.
    expect(messages).toHaveLength(3);
  });

  it('a stop is never delayed by the floor — the window is hidden moments later', () => {
    // `closeRecordingChrome()` hides Pulse right after stop, so a line held back
    // for even a second may never be spoken.
    const { messages } = run([
      { kind: 'listening', nowMs: T0 },
      { kind: 'inactive', nowMs: T0 + 100 },
    ]);
    expect(messages[1]).toBe('Recording stopped.');
  });

  it('costs three announcements for a healthy meeting, whatever its length', () => {
    // The whole justification for choosing state transitions over content: the
    // cost is bounded by construction, not by the vendor`s segmentation rate.
    // The same meeting under a container-level `aria-live` measured 95.5
    // announcements per MINUTE.
    const steps: CaptureAnnouncerInput[] = [{ kind: 'listening', nowMs: T0 }];
    for (let i = 1; i <= 2_232; i++) {
      // 37.2 min at 1 Hz — the longer of the two real decrypted meetings.
      steps.push({ kind: i < 8 ? 'listening' : 'captioning', nowMs: T0 + i * 1_000 });
    }
    steps.push({ kind: 'inactive', nowMs: T0 + 2_233_000 });
    const { messages } = run(steps);
    expect(messages).toEqual([
      'Recording started. Waiting for the first captions.',
      'Captions are coming through.',
      'Recording stopped.',
    ]);
  });

  it('starts a fresh session from zero after a stop', () => {
    const { messages } = run([
      { kind: 'listening', nowMs: T0 },
      { kind: 'inactive', nowMs: T0 + 60_000 },
      { kind: 'listening', nowMs: T0 + 120_000 },
    ]);
    expect(messages[2]).toBe('Recording started. Waiting for the first captions.');
  });
});
