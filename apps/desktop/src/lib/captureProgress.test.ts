import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import {
  CAPTURE_AUDIBLE_LEVEL,
  CAPTURE_BLOCKED_LABEL,
  CAPTURE_FIRST_CAPTION_HINT,
  CAPTURE_LISTENING_LABEL,
  CAPTURE_SILENCE_HINT_MS,
  CAPTURE_SLOW_CAPTION_MS,
  type CaptureProgressInput,
  captureProgressState,
} from './captureProgress.js';
import { userMessageForQuotaReason } from './userFacingError.js';

function state(overrides: Partial<CaptureProgressInput> = {}) {
  return captureProgressState({
    status: 'recording',
    elapsedMs: 0,
    finalCount: 0,
    ...overrides,
  });
}

describe('captureProgressState (LUM-0134)', () => {
  it('renders nothing outside a live session', () => {
    for (const status of ['idle', 'stopping', 'stopped'] as const) {
      const s = state({ status, elapsedMs: 60_000, heardAudio: true, finalCount: 3 });
      expect(s.kind).toBe('inactive');
      expect(s.label).toBe('');
      expect(s.announcement).toBe('');
    }
  });

  it('says capture is on hold while paused, and pause outranks captions', () => {
    const s = state({ status: 'paused', elapsedMs: 90_000, finalCount: 12, heardAudio: true });
    expect(s.kind).toBe('paused');
    expect(s.label).toBe('Paused');
    expect(s.detail).toBe('Audio capture is on hold.');
  });

  it('starts optimistic: the first seconds reuse the expanded panel copy verbatim', () => {
    const s = state({ elapsedMs: 1_500 });
    expect(s.kind).toBe('listening');
    expect(s.label).toBe(CAPTURE_LISTENING_LABEL);
    expect(s.detail).toBe(CAPTURE_FIRST_CAPTION_HINT);
  });

  it('reports "no sound picked up yet" only after the silence grace window', () => {
    expect(state({ elapsedMs: CAPTURE_SILENCE_HINT_MS - 1 }).kind).toBe('listening');
    const s = state({ elapsedMs: CAPTURE_SILENCE_HINT_MS });
    expect(s.kind).toBe('silent');
    expect(s.detail).toBe('No sound picked up yet.');
    // Silence is legitimate — it must not read as a failure.
    expect(`${s.label} ${s.detail}`.toLowerCase()).not.toMatch(/error|fail|problem|broken|check/);
  });

  it('treats an instantaneous audible frame as sound even without the latch', () => {
    expect(state({ elapsedMs: 30_000, audioLevel: CAPTURE_AUDIBLE_LEVEL }).kind).toBe('waiting');
    expect(state({ elapsedMs: 30_000, audioLevel: CAPTURE_AUDIBLE_LEVEL / 2 }).kind).toBe('silent');
  });

  it('holds the sound verdict through inter-word silence via the sticky latch', () => {
    // audioLevel is 0 between syllables; without the latch this would flap to 'silent'.
    const s = state({ elapsedMs: CAPTURE_SILENCE_HINT_MS + 500, audioLevel: 0, heardAudio: true });
    expect(s.kind).toBe('listening');
  });

  it('explains a late finalizer once sound has been arriving for a while', () => {
    expect(state({ elapsedMs: CAPTURE_SLOW_CAPTION_MS - 1, heardAudio: true }).kind).toBe(
      'listening'
    );
    const s = state({ elapsedMs: CAPTURE_SLOW_CAPTION_MS, heardAudio: true });
    expect(s.kind).toBe('waiting');
    expect(s.detail).toBe('Sound is coming through. Captions are still on the way.');
    // The 01:04 ElevenLabs lane: still capture-health copy, still no error framing.
    expect(state({ elapsedMs: 64_000, heardAudio: true }).kind).toBe('waiting');
  });

  it('switches to the captions-flowing state on the first final, and stays there', () => {
    const s = state({ elapsedMs: 14_000, heardAudio: true, finalCount: 1 });
    expect(s.kind).toBe('captioning');
    expect(s.label).toBe(CAPTURE_LISTENING_LABEL);
    expect(s.detail).toContain('open Captions');
    // A silent stretch after captions landed must not bounce back to 'silent'.
    expect(state({ elapsedMs: 300_000, audioLevel: 0, finalCount: 9 }).kind).toBe('captioning');
  });

  it('announces a flat sentence for the aria-live region', () => {
    const s = state({ elapsedMs: 1_000 });
    expect(s.announcement).toBe(`Listening. ${CAPTURE_FIRST_CAPTION_HINT}`);
    expect(s.announcement).not.toContain('…');
    expect(state({ status: 'paused' }).announcement).toBe('Paused. Audio capture is on hold.');
  });

  it('tolerates a garbage heartbeat instead of mislabelling capture', () => {
    // A non-finite or negative duration degrades to the optimistic early state
    // rather than jumping the user straight to "no sound picked up yet".
    expect(state({ elapsedMs: Number.NaN, audioLevel: Number.NaN }).kind).toBe('listening');
    expect(state({ elapsedMs: -5_000 }).kind).toBe('listening');
    expect(state({ elapsedMs: Number.POSITIVE_INFINITY }).kind).toBe('listening');
  });

  it('never implies accuracy, verification, or a vendor in any state', () => {
    const inputs: Partial<CaptureProgressInput>[] = [
      { status: 'paused' },
      { elapsedMs: 0 },
      { elapsedMs: 10_000 },
      { elapsedMs: 60_000, heardAudio: true },
      { elapsedMs: 60_000, heardAudio: true, finalCount: 4 },
    ];
    const banned =
      /accurate|accuracy|correct|verified|verify|transcrib|speechmatics|soniox|elevenlabs|assembly|deepgram|whisper/i;
    for (const input of inputs) {
      const s = state(input);
      expect(`${s.label} ${s.detail} ${s.announcement}`).not.toMatch(banned);
    }
  });

  it('keeps one vocabulary with the expanded panel placeholder', () => {
    // Guards against the collapsed header and the panel drifting into two
    // different sets of copy for the same wait.
    const here = dirname(fileURLToPath(import.meta.url));
    const panel = readFileSync(join(here, '../windows/PulseTranscriptPanel.tsx'), 'utf8');
    expect(panel).toContain(CAPTURE_LISTENING_LABEL);
    expect(panel).toContain(CAPTURE_FIRST_CAPTION_HINT);
  });
});

describe('captureProgressState — a refused stream (LUM-0174)', () => {
  const PLAN = userMessageForQuotaReason('subscription_inactive');

  it('reports the refusal instead of any form of "captions are coming"', () => {
    const s = state({ elapsedMs: 2_000, blockedMessage: PLAN });
    expect(s.kind).toBe('blocked');
    expect(s.label).toBe(CAPTURE_BLOCKED_LABEL);
    expect(s.detail).toBe(PLAN);
    expect(`${s.label} ${s.detail}`).not.toContain(CAPTURE_LISTENING_LABEL);
    expect(`${s.label} ${s.detail}`).not.toContain(CAPTURE_FIRST_CAPTION_HINT);
  });

  it('outranks every other state, including captions that already landed', () => {
    // `maybe_stop_live_for_quota` can refuse mid-session, after finals exist.
    // "Captions are coming through" would then be false about the rest of it.
    const cases: Partial<CaptureProgressInput>[] = [
      { elapsedMs: 0 },
      { elapsedMs: CAPTURE_SILENCE_HINT_MS },
      { elapsedMs: CAPTURE_SLOW_CAPTION_MS, heardAudio: true },
      { elapsedMs: 300_000, heardAudio: true, finalCount: 42 },
      { status: 'paused', elapsedMs: 90_000, finalCount: 12 },
    ];
    for (const input of cases) {
      expect(state({ ...input, blockedMessage: PLAN }).kind).toBe('blocked');
    }
  });

  it('carries the same sentence to the screen and to the live region', () => {
    // One string. A parallel announcement is how the two drift apart.
    const s = state({ blockedMessage: PLAN });
    expect(s.announcement).toBe(`${CAPTURE_BLOCKED_LABEL}. ${PLAN}`);
    expect(s.announcement).toContain(s.detail);
  });

  it('names the remedy for every reason the backend can actually emit', () => {
    // Enumerated from `cloud/quota.rs` (live_block_reason / live_continue_blocked)
    // and the API's 402/429 bodies — not invented.
    const reasons = [
      'subscription_inactive',
      'minutes_exhausted',
      'snapshot_expired',
      'concurrency_limit',
      null,
    ] as const;
    for (const reason of reasons) {
      const s = state({ blockedMessage: userMessageForQuotaReason(reason) });
      expect(s.kind).toBe('blocked');
      // Every one of these tells the user where to go next.
      expect(s.detail).toMatch(/lumen\.app|Settings|Upgrade|Stop it first/);
    }
  });

  it('ignores a blank message rather than showing an empty refusal', () => {
    expect(state({ elapsedMs: 1_000, blockedMessage: '   ' }).kind).toBe('listening');
    expect(state({ elapsedMs: 1_000, blockedMessage: null }).kind).toBe('listening');
  });

  it('still says nothing at all when no session is live', () => {
    expect(state({ status: 'idle', blockedMessage: PLAN }).kind).toBe('inactive');
  });
});
