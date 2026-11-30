import { describe, expect, it } from 'vitest';
import {
  JtiGuard,
  ProviderConfidenceAccumulator,
  type RelayDownFrame,
  type SonioxFinalFlushTrigger,
  SonioxPcmQueue,
  SonioxProgressTracker,
  SonioxSpeakerBoundaryTracker,
  isRelayInboundPayloadAllowed,
  partialCrossesSpeakerBoundary,
  relayInboundPayloadLimits,
  serializeRelayDownFrame,
  shouldFlushFinalRun,
  sonioxFinalBoundaryAtMs,
  sonioxFinalBoundaryReason,
  sonioxFinalizeControlText,
  sonioxLexicalEvidenceFromFinalToken,
  sonioxMeetingConfig,
  sonioxPartialTiming,
  sonioxPumpPolicy,
  sonioxRelayBufferLimits,
  sonioxUpstreamOptions,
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
  it('provisional_before_seed_and_future_no_clock_calls_leave_all_frontiers_unpoisoned', () => {
    const tracker = new SonioxSpeakerBoundaryTracker();
    const provisional = tracker.beginResponse();
    expect(tracker.observeProvisionalAtClock(provisional, 'B', null, 5_000, 9_000)).toEqual([]);
    expect(tracker.observeFinal(99, 'B', 5_000)).toEqual([]);
    expect(tracker.observeProvisional(99, 'B', 5_000)).toEqual([]);

    const seed = tracker.beginResponse();
    expect(tracker.observeFinalAtClock(seed, 'A', null, 4_500, 8_500)).toEqual([]);
    const valid = tracker.beginResponse();
    expect(tracker.observeFinalAtClock(valid, 'B', null, 4_700, 8_700)).toMatchObject([
      { boundaryStability: 'final', observationSequence: valid, atMs: 4_700 },
    ]);
  });

  it('malformed_labels_and_invalid_sequences_never_poison_final_or_provisional_clock_frontiers', () => {
    for (const invalidLabel of ['', 'é', 'x'.repeat(65)]) {
      const finalTracker = new SonioxSpeakerBoundaryTracker();
      expect(
        finalTracker.observeFinalAtClock(finalTracker.beginResponse(), 'A', null, 4_000, 8_000)
      ).toEqual([]);
      expect(
        finalTracker.observeFinalAtClock(
          finalTracker.beginResponse(),
          invalidLabel,
          null,
          5_000,
          9_000
        )
      ).toEqual([]);
      expect(
        finalTracker.observeFinalAtClock(finalTracker.beginResponse(), 'B', null, 4_500, 8_500)
      ).toMatchObject([{ boundaryStability: 'final', atMs: 4_500 }]);

      const provisionalTracker = new SonioxSpeakerBoundaryTracker();
      provisionalTracker.observeFinalAtClock(
        provisionalTracker.beginResponse(),
        'A',
        null,
        4_000,
        8_000
      );
      expect(
        provisionalTracker.observeProvisionalAtClock(
          provisionalTracker.beginResponse(),
          invalidLabel,
          null,
          5_000,
          9_000
        )
      ).toEqual([]);
      expect(
        provisionalTracker.observeProvisionalAtClock(
          provisionalTracker.beginResponse(),
          'B',
          null,
          4_500,
          8_500
        )
      ).toMatchObject([{ boundaryStability: 'provisional', atMs: 4_500 }]);
    }

    const invalidSequence = new SonioxSpeakerBoundaryTracker();
    invalidSequence.observeFinalAtClock(invalidSequence.beginResponse(), 'A', null, 4_000, 8_000);
    expect(invalidSequence.observeFinalAtClock(0, 'B', null, 5_000, 9_000)).toEqual([]);
    expect(
      invalidSequence.observeFinalAtClock(invalidSequence.beginResponse(), 'B', null, 4_500, 8_500)
    ).toMatchObject([{ boundaryStability: 'final', atMs: 4_500 }]);
  });

  it('invalid_sequence_never_poison_final_clock_frontier', () => {
    const tracker = new SonioxSpeakerBoundaryTracker();
    tracker.observeFinalAtClock(tracker.beginResponse(), 'A', null, 4_000, 8_000);
    expect(tracker.observeFinalAtClock(0, 'B', null, 5_000, 9_000)).toEqual([]);
    expect(
      tracker.observeFinalAtClock(tracker.beginResponse(), 'B', null, 4_500, 8_500)
    ).toMatchObject([{ boundaryStability: 'final', atMs: 4_500 }]);
  });

  it('future_sequence_and_missing_cut_do_not_poison_final_or_provisional_frontiers', () => {
    for (const stability of ['final', 'provisional'] as const) {
      const future = new SonioxSpeakerBoundaryTracker();
      const seed = future.beginResponse();
      expect(future.observeFinalAtClock(seed, 'A', null, 4_000, 8_000)).toEqual([]);
      const observeFuture =
        stability === 'final'
          ? future.observeFinalAtClock.bind(future)
          : future.observeProvisionalAtClock.bind(future);
      expect(observeFuture(99, 'B', null, 5_000, 9_000)).toEqual([]);
      const current = future.beginResponse();
      expect(observeFuture(current, 'B', null, 4_500, 8_500)).toMatchObject([
        { boundaryStability: stability, observationSequence: current, atMs: 4_500 },
      ]);

      const missingCut = new SonioxSpeakerBoundaryTracker();
      missingCut.observeFinalAtClock(missingCut.beginResponse(), 'A', null, 4_000, 8_000);
      const invalid = missingCut.beginResponse();
      const observeMissing =
        stability === 'final'
          ? missingCut.observeFinalAtClock.bind(missingCut)
          : missingCut.observeProvisionalAtClock.bind(missingCut);
      expect(observeMissing(invalid, 'B', null, null, 9_000)).toEqual([]);
      const valid = missingCut.beginResponse();
      expect(observeMissing(valid, 'B', null, 4_500, 8_500)).toMatchObject([
        { boundaryStability: stability, observationSequence: valid, atMs: 4_500 },
      ]);
    }
  });

  it('stale_pending_effective_cut_is_validated_before_any_new_raw_cut_or_clock', () => {
    for (const finalRawCut of [null, 19_900] as const) {
      const tracker = new SonioxSpeakerBoundaryTracker();
      tracker.observeFinalAtClock(tracker.beginResponse(), 'A', null, 1_000, 1_000);
      expect(
        tracker.observeProvisionalAtClock(tracker.beginResponse(), 'B', null, 1_100, 1_100)
      ).toMatchObject([{ boundaryStability: 'provisional', atMs: 1_100 }]);

      const stale = tracker.beginResponse();
      expect(tracker.observeFinalAtClock(stale, 'B', null, finalRawCut, 20_000)).toEqual([]);

      const clear = tracker.beginResponse();
      expect(tracker.observeProvisionalAtClock(clear, 'A', null, null, 12_000)).toEqual([]);
      const valid = tracker.beginResponse();
      expect(tracker.observeFinalAtClock(valid, 'B', null, 12_000, 12_000)).toMatchObject([
        { boundaryStability: 'final', observationSequence: valid, atMs: 12_000 },
      ]);
    }
  });

  it('matching_pending_cut_precedes_invalid_raw_time_and_invalid_no_clock_seed_is_atomic', () => {
    const tracker = new SonioxSpeakerBoundaryTracker();
    tracker.observeFinalAtClock(tracker.beginResponse(), 'A', null, 1_000, 1_000);
    const pending = tracker.beginResponse();
    expect(tracker.observeProvisionalAtClock(pending, 'B', null, 1_100, 1_100)).toMatchObject([
      { boundaryStability: 'provisional', atMs: 1_100 },
    ]);
    const confirmed = tracker.beginResponse();
    expect(
      tracker.observeFinalAtClock(confirmed, 'B', Number.MAX_SAFE_INTEGER, null, 1_200)
    ).toMatchObject([{ boundaryStability: 'final', atMs: 1_100 }]);

    const direct = new SonioxSpeakerBoundaryTracker();
    expect(direct.observeFinal(direct.beginResponse(), 'A', -1)).toEqual([]);
    expect(direct.observeFinal(direct.beginResponse(), 'B', 1_000)).toEqual([]);
    expect(direct.observeFinal(direct.beginResponse(), 'C', 1_200)).toMatchObject([
      { boundaryStability: 'final', atMs: 1_200 },
    ]);
  });

  it('malformed_label_never_poison_provisional_clock_frontier', () => {
    const tracker = new SonioxSpeakerBoundaryTracker();
    tracker.observeFinalAtClock(tracker.beginResponse(), 'A', null, 4_000, 8_000);
    expect(
      tracker.observeProvisionalAtClock(tracker.beginResponse(), 'é', null, 5_000, 9_000)
    ).toEqual([]);
    expect(
      tracker.observeProvisionalAtClock(tracker.beginResponse(), 'B', null, 4_500, 8_500)
    ).toMatchObject([{ boundaryStability: 'provisional', atMs: 4_500 }]);
  });

  it('rejects two-sided clock poison before comparison state and later emits valid B once', () => {
    const tracker = new SonioxSpeakerBoundaryTracker();
    const seed = tracker.beginResponse();
    expect(tracker.observeFinalAtClock(seed, 'A', null, 4_000, 4_000)).toEqual([]);

    for (const cut of [Number.MAX_SAFE_INTEGER, 4_251, -8_001]) {
      const poisoned = tracker.beginResponse();
      expect(tracker.observeFinalAtClock(poisoned, 'B', null, cut, 4_000)).toEqual([]);
    }

    const valid = tracker.beginResponse();
    expect(tracker.observeFinalAtClock(valid, 'B', null, 4_100, 4_100)).toMatchObject([
      { boundaryStability: 'final', atMs: 4_100 },
    ]);
    expect(tracker.observeFinalAtClock(valid, 'B', null, 4_100, 4_100)).toEqual([]);
  });

  it('rejects regressing route clocks and cuts without occupying provisional confirmation', () => {
    const tracker = new SonioxSpeakerBoundaryTracker();
    expect(tracker.observeFinalAtClock(tracker.beginResponse(), 'A', null, 8_000, 8_000)).toEqual(
      []
    );
    expect(
      tracker.observeProvisionalAtClock(tracker.beginResponse(), 'B', 8_100, 8_100, 7_999)
    ).toEqual([]);
    expect(
      tracker.observeProvisionalAtClock(tracker.beginResponse(), 'B', 7_999, 7_999, 8_100)
    ).toEqual([]);
    const first = tracker.beginResponse();
    expect(tracker.observeProvisionalAtClock(first, 'B', 8_100, 8_100, 8_100)).toMatchObject([
      { boundaryStability: 'provisional', observationSequence: first, atMs: 8_100 },
    ]);
    expect(
      tracker.observeProvisionalAtClock(tracker.beginResponse(), 'B', null, null, 8_200)
    ).toMatchObject([{ boundaryStability: 'provisional', atMs: 8_100 }]);
  });

  it('speaker_boundary_wire_is_strict_and_contains_no_identity_material', () => {
    const serialized = serializeRelayDownFrame({
      t: 'speaker_boundary',
      boundaryReason: 'speaker_change',
      boundaryStability: 'final',
      observationSequence: 7,
      atMs: 4_200,
    });
    const frame = JSON.parse(serialized) as Record<string, unknown>;
    expect(frame).toEqual({
      t: 'speaker_boundary',
      boundaryReason: 'speaker_change',
      boundaryStability: 'final',
      observationSequence: 7,
      atMs: 4_200,
    });
    for (const forbidden of [
      'speaker',
      'oldSpeaker',
      'newSpeaker',
      'label',
      'text',
      'profile',
      'participant',
      'confidence',
    ]) {
      expect(frame).not.toHaveProperty(forbidden);
    }

    for (const invalid of [
      { boundaryReason: 'endpoint', boundaryStability: 'final' },
      { boundaryReason: 'speaker_change', boundaryStability: 'certain' },
      { boundaryReason: 'speaker_change' },
    ]) {
      expect(() =>
        serializeRelayDownFrame({
          t: 'speaker_boundary',
          observationSequence: 1,
          atMs: 1,
          ...invalid,
        } as never)
      ).toThrow('invalid relay speaker boundary');
    }
  });

  it('provisional_change_requires_a_distinct_repeated_response_or_final_token', () => {
    const tracker = new SonioxSpeakerBoundaryTracker();
    const first = tracker.beginResponse();
    expect(tracker.observeFinal(first, '1', 1_000)).toEqual([]);

    const provisional = tracker.beginResponse();
    expect(tracker.observeProvisional(provisional, '2', 1_000)).toMatchObject([
      { boundaryStability: 'provisional', observationSequence: provisional, atMs: 1_000 },
    ]);
    expect(tracker.observeProvisional(provisional, '2', 1_020)).toEqual([]);

    const repeated = tracker.beginResponse();
    // The first provisional caused the ordinary transcript/UI flush, so the
    // current segment no longer has an end time. Comparison state must retain
    // and reuse the original cut independently.
    expect(tracker.observeProvisional(repeated, '2', null)).toMatchObject([
      { boundaryStability: 'provisional', observationSequence: repeated, atMs: 1_000 },
    ]);

    const returned = tracker.beginResponse();
    expect(tracker.observeFinal(returned, '1', 1_100)).toEqual([]);
    const replaced = tracker.beginResponse();
    expect(tracker.observeFinal(replaced, '2', 1_240)).toMatchObject([
      { boundaryStability: 'final', observationSequence: replaced, atMs: 1_240 },
    ]);

    const confirmed = tracker.beginResponse();
    expect(tracker.observeFinal(confirmed, '2', 1_400)).toEqual([]);
  });

  it('relay_final_confirmation_survives_provisional_ui_flush', () => {
    const tracker = new SonioxSpeakerBoundaryTracker();
    tracker.observeFinal(tracker.beginResponse(), '1', 800);
    tracker.observeProvisional(tracker.beginResponse(), '2', 900);

    // Transcript/UI segment state is reset by the ordinary speaker-change flush.
    // Boundary comparison state is deliberately a separate object.
    const confirmation = tracker.observeFinal(tracker.beginResponse(), '2', 1_300);
    expect(confirmation).toMatchObject([{ boundaryStability: 'final', atMs: 900 }]);
  });

  it('relay_endpoint_reset_final_change_uses_current_safe_start_without_poisoning_state', () => {
    const tracker = new SonioxSpeakerBoundaryTracker();
    tracker.observeFinal(tracker.beginResponse(), 'A', 4_000);

    // `<end>` flushed/reset the UI segment, so the later response has no old
    // `endMs`. The final B token's start is the same label-free cut direct uses.
    const finalB = { text: 'B begins', is_final: true, speaker: 'B', start_ms: 5_000 };
    const changed = tracker.observeFinal(
      tracker.beginResponse(),
      finalB.speaker,
      sonioxFinalBoundaryAtMs(null, finalB.start_ms)
    );
    expect(changed).toMatchObject([
      { boundaryStability: 'final', atMs: 5_000, observationSequence: 2 },
    ]);

    const invalid = new SonioxSpeakerBoundaryTracker();
    invalid.observeFinal(invalid.beginResponse(), 'A', 4_000);
    expect(invalid.observeFinal(invalid.beginResponse(), 'B', null)).toEqual([]);
    expect(
      invalid.observeFinal(
        invalid.beginResponse(),
        'B',
        sonioxFinalBoundaryAtMs(null, Number.MAX_SAFE_INTEGER + 1)
      )
    ).toEqual([]);
    expect(invalid.observeFinal(invalid.beginResponse(), 'B', 5_000)).toMatchObject([
      { boundaryStability: 'final', atMs: 5_000 },
    ]);
  });

  it('relay_observation_sequence_is_once_per_parsed_upstream_response', () => {
    const tracker = new SonioxSpeakerBoundaryTracker();
    tracker.observeFinal(tracker.beginResponse(), '1', 1_000);
    const response = tracker.beginResponse();
    const first = tracker.observeFinal(response, '2', 4_000);
    const second = tracker.observeFinal(response, '3', 8_000);

    expect([...first, ...second]).toMatchObject([
      { observationSequence: response, atMs: 4_000, boundaryStability: 'final' },
      { observationSequence: response, atMs: 8_000, boundaryStability: 'final' },
    ]);
    expect(tracker.beginResponse()).toBe(response + 1);
  });

  it('relay_boundary_rejects_nonfinite_fractional_negative_and_unsafe_numbers', () => {
    for (const [observationSequence, atMs] of [
      [0, 1],
      [-1, 1],
      [1.5, 1],
      [Number.NaN, 1],
      [Number.POSITIVE_INFINITY, 1],
      [Number.MAX_SAFE_INTEGER + 1, 1],
      [1, -1],
      [1, 1.5],
      [1, Number.NaN],
      [1, Number.POSITIVE_INFINITY],
      [1, Number.MAX_SAFE_INTEGER + 1],
    ]) {
      expect(() =>
        serializeRelayDownFrame({
          t: 'speaker_boundary',
          boundaryReason: 'speaker_change',
          boundaryStability: 'final',
          observationSequence,
          atMs,
        } as never)
      ).toThrow('invalid relay speaker boundary');
    }
  });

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

  it('sends the Soniox key with the connection and never in the start request (LUM-0337)', () => {
    const options = sonioxUpstreamOptions('secret');
    expect(options.headers).toEqual({ Authorization: 'Bearer secret' });
    expect(options.handshakeTimeout).toBe(8_000);
    for (const config of [
      sonioxMeetingConfig(),
      sonioxMeetingConfig({
        enabled: true,
        latencyAdjustmentLevel: 2,
        sensitivity: 0.3,
        maxDelayMs: 1500,
      }),
    ]) {
      expect(config).not.toHaveProperty('api_key');
      expect(JSON.stringify(config)).not.toContain('secret');
    }
  });

  it('sends endpoint tuning only when endpoint detection is enabled', () => {
    expect(sonioxMeetingConfig().model).toBe('stt-rt-v6');
    expect(sonioxMeetingConfig().enable_endpoint_detection).toBe(true);

    const enabled = sonioxMeetingConfig({
      enabled: true,
      latencyAdjustmentLevel: 2,
      sensitivity: 0.3,
      maxDelayMs: 1500,
    });
    expect(enabled.enable_endpoint_detection).toBe(true);
    expect(enabled.endpoint_latency_adjustment_level).toBe(2);
    expect(enabled.endpoint_sensitivity).toBe(0.3);
    expect(enabled.max_endpoint_delay_ms).toBe(1500);

    const disabled = sonioxMeetingConfig({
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
