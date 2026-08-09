import { describe, expect, it } from 'vitest';
import {
  JtiGuard,
  ProviderConfidenceAccumulator,
  type RelayDownFrame,
  type SonioxFinalFlushTrigger,
  SonioxPcmQueue,
  SonioxProgressTracker,
  isRelayInboundPayloadAllowed,
  partialCrossesSpeakerBoundary,
  relayInboundPayloadLimits,
  serializeRelayDownFrame,
  shouldFlushFinalRun,
  sonioxFinalBoundaryReason,
  sonioxFinalizeControlText,
  sonioxLexicalEvidenceFromFinalToken,
  sonioxMeetingConfig,
  sonioxPartialTiming,
  sonioxPumpPolicy,
  sonioxRelayBufferLimits,
  stableRelayErrorCode,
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
  it.each<[SonioxFinalFlushTrigger, string]>([
    ['duration_cap', 'storage'],
    ['endpoint', 'endpoint'],
    ['speaker_change', 'speaker_change'],
    ['finished', 'finished'],
  ])('serializes the %s trigger as the %s final boundary', (trigger, expectedReason) => {
    const frame: RelayDownFrame = {
      t: 'final',
      text: 'Synthetic relay transcript',
      startMs: 100,
      endMs: 900,
      boundaryReason: sonioxFinalBoundaryReason(trigger),
    };

    expect(JSON.parse(serializeRelayDownFrame(frame))).toMatchObject({
      t: 'final',
      boundaryReason: expectedReason,
    });
  });

  it('refuses a final boundary reason outside the wire allowlist', () => {
    const invalidFrame = {
      t: 'final',
      text: 'Synthetic relay transcript',
      startMs: 100,
      endMs: 900,
      boundaryReason: 'provider_secret',
    } as unknown as RelayDownFrame;

    expect(() => serializeRelayDownFrame(invalidFrame)).toThrow('invalid relay final boundary');
  });

  it('keeps missing confidence distinct from a genuine zero', () => {
    const confidence = new ProviderConfidenceAccumulator();
    confidence.observe(undefined);
    confidence.observe(Number.NaN);
    expect(confidence.value()).toBeUndefined();
    confidence.observe(0);
    confidence.observe(0.8);
    expect(confidence.value()).toBe(0.4);
    confidence.reset();
    expect(confidence.value()).toBeUndefined();
  });

  it('normalizes final tokens into timestamped lexical evidence', () => {
    expect(
      sonioxLexicalEvidenceFromFinalToken({
        text: ' Alice',
        start_ms: 120,
        end_ms: 360,
        confidence: 0.92,
      })
    ).toEqual({ text: ' Alice', startMs: 120, endMs: 360, score: 0.92 });
    expect(
      sonioxLexicalEvidenceFromFinalToken({ text: 'ships', start_ms: 360, end_ms: 700 })
    ).toEqual({ text: 'ships', startMs: 360, endMs: 700 });
    expect(
      sonioxLexicalEvidenceFromFinalToken({
        text: '   ',
        start_ms: 700,
        end_ms: 710,
        confidence: 0.8,
      })
    ).toBeUndefined();
  });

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

describe('Relay inbound WebSocket payload limits', () => {
  it('bounds desktop PCM and upstream vendor events before copy or JSON parsing', () => {
    const limits = relayInboundPayloadLimits();

    expect(limits).toEqual({
      desktopClientBytes: 64 * 1024,
      sonioxUpstreamBytes: 1024 * 1024,
    });
    expect(isRelayInboundPayloadAllowed(limits.desktopClientBytes, limits.desktopClientBytes)).toBe(
      true
    );
    expect(
      isRelayInboundPayloadAllowed(limits.desktopClientBytes + 1, limits.desktopClientBytes)
    ).toBe(false);
    expect(
      isRelayInboundPayloadAllowed(limits.sonioxUpstreamBytes, limits.sonioxUpstreamBytes)
    ).toBe(true);
    expect(
      isRelayInboundPayloadAllowed(limits.sonioxUpstreamBytes + 1, limits.sonioxUpstreamBytes)
    ).toBe(false);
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

describe('Soniox relay completion barrier', () => {
  it('uses the documented finalize control frame', () => {
    expect(JSON.parse(sonioxFinalizeControlText())).toEqual({ type: 'finalize' });
  });
});

describe('Relay error telemetry', () => {
  it('persists only a stable bounded discriminator', () => {
    expect(stableRelayErrorCode('soniox', 'request_timeout')).toBe('soniox:request_timeout');
    expect(stableRelayErrorCode('soniox', ' key=secret/a ')).toBe('soniox:error');
    expect(stableRelayErrorCode('relay', undefined)).toBe('relay:error');
    expect(stableRelayErrorCode('vendor', 'x'.repeat(100))).toBe('vendor:error');
  });
});
