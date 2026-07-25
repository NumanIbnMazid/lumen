import { describe, expect, it } from 'vitest';
import {
  JtiGuard,
  SonioxPcmQueue,
  SonioxProgressTracker,
  partialCrossesSpeakerBoundary,
  shouldFlushFinalRun,
  sonioxMeetingConfig,
  sonioxPartialTiming,
  sonioxPumpPolicy,
  sonioxRelayBufferLimits,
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
  it('sends endpoint tuning only when endpoint detection is enabled', () => {
    expect(sonioxMeetingConfig('secret').enable_endpoint_detection).toBe(true);

    const enabled = sonioxMeetingConfig('secret', {
      enabled: true,
      latencyAdjustmentLevel: 2,
      sensitivity: 0.3,
      maxDelayMs: 1500,
    });
    expect(enabled.enable_endpoint_detection).toBe(true);
    expect(enabled.endpoint_latency_adjustment_level).toBe(2);
    expect(enabled.endpoint_sensitivity).toBe(0.3);
    expect(enabled.max_endpoint_delay_ms).toBe(1500);

    const disabled = sonioxMeetingConfig('secret', {
      enabled: false,
      latencyAdjustmentLevel: 2,
      sensitivity: 0.3,
      maxDelayMs: 1500,
    });
    expect(disabled.enable_endpoint_detection).toBe(false);
    expect(disabled).not.toHaveProperty('endpoint_latency_adjustment_level');
    expect(disabled).not.toHaveProperty('endpoint_sensitivity');
    expect(disabled).not.toHaveProperty('max_endpoint_delay_ms');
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

  it('opens a new live row when provisional words belong to another speaker', () => {
    expect(partialCrossesSpeakerBoundary('1', '2')).toBe(true);
    expect(partialCrossesSpeakerBoundary('1', '1')).toBe(false);
    expect(partialCrossesSpeakerBoundary('1', undefined)).toBe(false);
    expect(partialCrossesSpeakerBoundary(undefined, '2')).toBe(false);
  });
});

describe('Soniox serialized upstream audio queue', () => {
  it('keeps hidden wire backlog below the live-lag budget', () => {
    expect(sonioxRelayBufferLimits()).toEqual({
      applicationQueueMs: 60_000,
      socketBufferMs: 3_000,
    });
  });

  it('keeps fallback-relay delivery near realtime even under backlog', () => {
    expect(sonioxPumpPolicy(120 * 32)).toEqual({ intervalMs: 100, maxBurstPackets: 3 });
    expect(sonioxPumpPolicy(300 * 32)).toEqual({ intervalMs: 100, maxBurstPackets: 3 });
    expect(sonioxPumpPolicy(600 * 32)).toEqual({ intervalMs: 100, maxBurstPackets: 4 });
    expect(sonioxPumpPolicy(1_500 * 32)).toEqual({ intervalMs: 100, maxBurstPackets: 6 });
  });

  it('coalesces six desktop 20ms frames into one official-example 120ms packet', () => {
    const queue = new SonioxPcmQueue();
    for (let i = 0; i < 5; i += 1) queue.push(Buffer.alloc(640, i));
    expect(queue.take()).toBeNull();
    queue.push(Buffer.alloc(640, 5));
    expect(queue.take()).toHaveLength(3_840);
    expect(queue.queuedBytes).toBe(0);
  });

  it('absorbs the observed 44-second stall without deleting speaker evidence', () => {
    const queue = new SonioxPcmQueue();
    expect(queue.push(Buffer.alloc(45_000 * 32, 1))).toBe(0);
    expect(queue.queuedBytes).toBe(45_000 * 32);
    expect(queue.push(Buffer.alloc(20_000 * 32, 2))).toBe(5_000 * 32);
    expect(queue.queuedBytes).toBe(60_000 * 32);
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
