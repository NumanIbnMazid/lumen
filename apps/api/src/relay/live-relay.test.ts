import { describe, expect, it } from 'vitest';
import {
  JtiGuard,
  SonioxPcmQueue,
  SonioxProgressTracker,
  SonioxSegmentAssembler,
  shouldFlushFinalRun,
  sonioxMeetingConfig,
  sonioxPartialTiming,
  sonioxPumpPolicy,
} from './live-relay.js';

describe('JtiGuard — relay ticket single-use / replay defense', () => {
  it('allows a jti once and refuses the replay', () => {
    const g = new JtiGuard();
    const exp = Date.now() + 30_000;
    expect(g.tryUse('jti-1', exp)).toBe(true);
    expect(g.tryUse('jti-1', exp)).toBe(false); // replay refused
    expect(g.tryUse('jti-2', exp)).toBe(true); // distinct ticket ok
  });

  it('sweeps expired jtis so the set stays bounded and old ids free up', () => {
    const g = new JtiGuard();
    // Already-expired entry: recorded, but a later sweep drops it. We assert the
    // replay guard still holds within the (short) validity window.
    const past = Date.now() - 1;
    expect(g.tryUse('old', past)).toBe(true);
    // A fresh call sweeps expired entries; 'old' is gone, so a reissued id with a
    // future exp is accepted (tickets are one-shot within their 30s window).
    expect(g.tryUse('old', Date.now() + 30_000)).toBe(true);
  });
});

describe('Soniox relay final-run flushing', () => {
  it('keeps meeting diarization context instead of forcing voice-agent endpoints', () => {
    const config = sonioxMeetingConfig('secret');
    expect(config.enable_endpoint_detection).toBe(false);
    expect(config).not.toHaveProperty('endpoint_latency_adjustment_level');
    expect(config).not.toHaveProperty('endpoint_sensitivity');
    expect(config).not.toHaveProperty('max_endpoint_delay_ms');
  });

  it('flushes finalized runs once they are long enough for live speaker evidence', () => {
    expect(shouldFlushFinalRun(1000, 2199, true)).toBe(false);
    expect(shouldFlushFinalRun(1000, 2200, true)).toBe(true);
    expect(shouldFlushFinalRun(1000, 4000, false)).toBe(false);
    expect(shouldFlushFinalRun(null, 4000, true)).toBe(false);
  });

  it('keeps provisional captions on the live audio timeline after a final flush', () => {
    expect(sonioxPartialTiming(null, null, 45_120, 46_040)).toEqual({
      startMs: 45_120,
      endMs: 46_040,
    });
    expect(sonioxPartialTiming(40_000, 44_900, 45_120, 46_040)).toEqual({
      startMs: 40_000,
      endMs: 46_040,
    });
  });
});

describe('Soniox serialized upstream audio queue', () => {
  it('scales the SUSTAINED drain cadence with backlog so a deficit actually repays', () => {
    // Cruise: 120ms audio / 100ms deadline = 1.2x — no backlog, no acceleration.
    expect(sonioxPumpPolicy(120 * 32)).toEqual({ intervalMs: 100, maxBurstPackets: 3 });
    // Backlogged: interval shortens (cadence-based catch-up, small bursts kept).
    expect(sonioxPumpPolicy(300 * 32)).toEqual({ intervalMs: 80, maxBurstPackets: 3 });
    expect(sonioxPumpPolicy(600 * 32)).toEqual({ intervalMs: 60, maxBurstPackets: 4 });
    expect(sonioxPumpPolicy(1_500 * 32)).toEqual({ intervalMs: 40, maxBurstPackets: 6 });
  });

  it('coalesces six desktop 20ms frames into one official-example 120ms packet', () => {
    const queue = new SonioxPcmQueue();
    for (let i = 0; i < 5; i += 1) queue.push(Buffer.alloc(640, i));
    expect(queue.take()).toBeNull();
    queue.push(Buffer.alloc(640, 5));
    expect(queue.take()).toHaveLength(3_840);
    expect(queue.queuedBytes).toBe(0);
  });

  it('parks a stall recoverably: 8s cap absorbs backlog that a 2s cap deleted', () => {
    const queue = new SonioxPcmQueue();
    // 70_000 bytes (~2.2s) fits entirely now — the old 2s cap dropped 6_000 of it.
    expect(queue.push(Buffer.alloc(70_000, 1))).toBe(0);
    expect(queue.queuedBytes).toBe(70_000);
    // Only beyond 8s (256_000 bytes) does the queue shed oldest audio.
    expect(queue.push(Buffer.alloc(200_000, 2))).toBe(14_000);
    expect(queue.queuedBytes).toBe(256_000);
    expect(queue.take()).toHaveLength(3_840);
  });

  it('supports a caller-supplied cap without ever exceeding it', () => {
    const queue = new SonioxPcmQueue();
    const fiveSeconds = 160_000;
    expect(queue.push(Buffer.alloc(96_000, 1), fiveSeconds)).toBe(0);
    expect(queue.queuedBytes).toBe(96_000);
    expect(queue.push(Buffer.alloc(80_000, 2), fiveSeconds)).toBe(16_000);
    expect(queue.queuedBytes).toBe(fiveSeconds);
  });
});

describe('SonioxSegmentAssembler — speaker-boundary correctness (label bleed)', () => {
  const tok = (
    text: string,
    startMs: number,
    endMs: number,
    speaker?: string
  ): { text: string; startMs: number; endMs: number; speaker?: string } => ({
    text,
    startMs,
    endMs,
    ...(speaker ? { speaker } : {}),
  });

  it('sends unlabeled boundary words to the NEW speaker when the label flips (no gap)', () => {
    const a = new SonioxSegmentAssembler();
    expect(a.pushFinal(tok('Thanks everyone.', 0, 900, '1'))).toEqual([]);
    // New turn starts — Soniox has not labeled the first words yet.
    expect(a.pushFinal(tok(' Well', 950, 1_150))).toEqual([]);
    expect(a.pushFinal(tok(' actually', 1_150, 1_500))).toEqual([]);
    // Label arrives late, on the third word of the new turn.
    const flushed = a.pushFinal(tok(' I disagree', 1_500, 2_100, '2'));
    expect(flushed).toEqual([{ text: 'Thanks everyone.', startMs: 0, endMs: 900, speaker: '1' }]);
    const tail = a.flush();
    expect(tail?.text).toBe('Well actually I disagree');
    expect(tail?.speaker).toBe('2');
    expect(tail?.startMs).toBe(950);
  });

  it('splits an unlabeled tail at a silence gap: before-gap stays with the old speaker', () => {
    const a = new SonioxSegmentAssembler();
    a.pushFinal(tok('So that is the plan', 0, 1_000, '1'));
    // Old speaker trails off (contiguous), then 600ms silence, then new speaker.
    a.pushFinal(tok(' okay.', 1_050, 1_400));
    a.pushFinal(tok(' Right,', 2_000, 2_300));
    const flushed = a.pushFinal(tok(' my turn', 2_300, 2_900, '2'));
    expect(flushed).toEqual([
      { text: 'So that is the plan okay.', startMs: 0, endMs: 1_400, speaker: '1' },
    ]);
    const tail = a.flush();
    expect(tail?.text).toBe('Right, my turn');
    expect(tail?.speaker).toBe('2');
  });

  it('absorbs the unlabeled tail when the SAME speaker keeps talking', () => {
    const a = new SonioxSegmentAssembler();
    a.pushFinal(tok('One', 0, 300, '1'));
    a.pushFinal(tok(' two', 300, 600));
    a.pushFinal(tok(' three', 600, 900, '1'));
    const seg = a.flush();
    expect(seg?.text).toBe('One two three');
    expect(seg?.speaker).toBe('1');
  });

  it('flush() (endpoint/finished/teardown) commits the tail with the current speaker', () => {
    const a = new SonioxSegmentAssembler();
    a.pushFinal(tok('Hello', 0, 400, '1'));
    a.pushFinal(tok(' world', 400, 800));
    const seg = a.flush();
    expect(seg?.text).toBe('Hello world');
    expect(seg?.speaker).toBe('1');
    expect(a.flush()).toBeNull(); // nothing left
  });

  it('bounds the unlabeled tail so a label drought cannot defer flushing forever', () => {
    const a = new SonioxSegmentAssembler();
    a.pushFinal(tok('Start', 0, 500, '1'));
    a.pushFinal(tok(' a', 500, 2_000));
    a.pushFinal(tok(' very long unlabeled run', 2_000, 4_000));
    // Tail exceeded 3s → absorbed into the labeled segment (bounded staleness).
    expect(a.segmentEndMs).toBe(4_000);
    expect(a.confirmedText()).toBe('Start a very long unlabeled run');
  });

  it('accumulates label-less streams unchanged (diarization off)', () => {
    const a = new SonioxSegmentAssembler();
    a.pushFinal(tok('No', 0, 200));
    a.pushFinal(tok(' labels', 200, 500));
    const seg = a.flush();
    expect(seg?.text).toBe('No labels');
    expect(seg?.speaker).toBeUndefined();
  });

  it('exposes confirmed text + timing including the tail for partial captions', () => {
    const a = new SonioxSegmentAssembler();
    a.pushFinal(tok('Seen', 100, 400, '1'));
    a.pushFinal(tok(' tail', 450, 700));
    expect(a.confirmedText()).toBe('Seen tail');
    expect(a.confirmedStartMs()).toBe(100);
    expect(a.confirmedEndMs()).toBe(700);
    expect(a.currentSpeaker).toBe('1');
  });
});

describe('Soniox relay progress clocks', () => {
  it('separates relay ingress, upstream send, vendor processing, and finality', () => {
    const tracker = new SonioxProgressTracker();
    tracker.noteAudioReceived(65_000 * 32);
    tracker.noteAudioSent(64_000 * 32);
    tracker.noteAudioDropped(1_000 * 32);
    tracker.noteProgress(62_500, 63_800);
    expect(tracker.progress(10_000, 6_400)).toEqual({
      relayAudioReceivedMs: 65_000,
      upstreamAudioSentMs: 64_000,
      upstreamQueueMs: 200,
      droppedAudioMs: 1_000,
      finalAudioProcMs: 62_500,
      totalAudioProcMs: 63_800,
      relayEmittedAtMs: 10_000,
    });
  });
});
