import { describe, expect, it } from 'vitest';
import type { SonioxRelayProgress } from './live-relay.js';
import {
  JtiGuard,
  SonioxPcmQueue,
  SonioxProgressTracker,
  classifyRelayHealth,
  maxHiddenWireAudioMs,
  shouldFlushFinalRun,
  sonioxDrainRate,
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

describe('classifyRelayHealth — names WHICH failure the relay is in (LUM-0107)', () => {
  const progress = (over: Partial<SonioxRelayProgress> = {}): SonioxRelayProgress => ({
    relayAudioReceivedMs: 100_000,
    upstreamAudioSentMs: 100_000,
    upstreamQueueMs: 0,
    droppedAudioMs: 0,
    finalAudioProcMs: 100_000,
    totalAudioProcMs: 100_000,
    relayEmittedAtMs: 0,
    ...over,
  });

  it('reports the caption lag the USER feels, from the vendor clock — not from bytes we wrote', () => {
    // The exact trap that hid the original bug: `sent` says we shipped every byte
    // (Node wrote them to the socket), so the old gauge read perfectly healthy —
    // while Soniox had processed only 58s of the 100s we captured.
    const h = classifyRelayHealth(progress({ totalAudioProcMs: 58_000 }), 30_000);
    expect(h.captionLagMs).toBe(42_000); // the owner's 42s, finally computed
    expect(h.vendorBacklogMs).toBe(42_000);
    expect(h.status).not.toBe('ok');
  });

  it('calls a stranded TLS buffer socket-backlog', () => {
    const h = classifyRelayHealth(progress({ totalAudioProcMs: 58_000 }), 30_000);
    expect(h.status).toBe('socket-backlog');
    expect(h.detail).toMatch(/TLS buffer/);
  });

  it('calls a slow vendor vendor-behind when the wire is clear', () => {
    const h = classifyRelayHealth(progress({ totalAudioProcMs: 58_000 }), 0);
    expect(h.status).toBe('vendor-behind');
    expect(h.detail).toMatch(/Soniox/);
  });

  it('ranks deleted audio above everything else — it is the only irreversible one', () => {
    // Even with the wire stranded, DELETED audio wins: the transcript has holes
    // and that speaker evidence is gone permanently.
    const h = classifyRelayHealth(
      progress({ totalAudioProcMs: 58_000, droppedAudioMs: 9_000 }),
      30_000
    );
    expect(h.status).toBe('dropping-audio');
  });

  it('stays quiet during normal finalization jitter', () => {
    const h = classifyRelayHealth(progress({ totalAudioProcMs: 98_500 }), 500);
    expect(h.status).toBe('ok');
    expect(h.captionLagMs).toBe(1_500);
  });
});

describe('Soniox serialized upstream audio queue', () => {
  it('uses bounded adaptive catch-up only when the relay queue is falling behind', () => {
    expect(sonioxPumpPolicy(120 * 32)).toEqual({ intervalMs: 100, maxBurstPackets: 3 });
    expect(sonioxPumpPolicy(600 * 32)).toEqual({ intervalMs: 60, maxBurstPackets: 4 });
    expect(sonioxPumpPolicy(1_500 * 32)).toEqual({ intervalMs: 40, maxBurstPackets: 6 });
  });

  // LUM-0107 — the owner-reported 42-48s caption lag that never recovered.
  // These assert the RECOVERY PROPERTY, not the constants: a backlog must drain
  // faster than realtime by enough that a deficit is repaid inside a meeting.
  it('drains a backlog strictly faster than realtime so caption lag is repayable', () => {
    expect(sonioxDrainRate(0)).toBeCloseTo(1.2); // idle: near-realtime cadence
    expect(sonioxDrainRate(600 * 32)).toBeCloseTo(2.0); // mild backlog
    expect(sonioxDrainRate(1_500 * 32)).toBeCloseTo(3.0); // real backlog: 3x catch-up
  });

  it('repays the owner-observed 42s deficit in seconds, not minutes', () => {
    // Net repayment = drainRate - 1 (live audio keeps arriving at 1x).
    const deficitS = 42;
    const netRepayPerSec = sonioxDrainRate(1_500 * 32) - 1; // 3.0x - 1x = 2.0x
    const secondsToRecover = deficitS / netRepayPerSec;
    expect(secondsToRecover).toBeLessThan(30); // was 42 / 0.2 = 210s => never recovered
  });

  // End-to-end replay of the owner's incident (LUM-0107) over simulated time:
  // live audio at 1x, a 60s transport stall drops the vendor to 0.25x (measured
  // from their log), then it clears. Asserts the lag actually RECOVERS — the
  // property the arithmetic tests above only imply.
  it('recovers from a 60s transport stall instead of plateauing for the meeting', () => {
    const run = (
      drainRate: (queueMs: number) => number,
      socketCapMs: number,
      queueCapMs: number,
      // What the VENDOR can consume once the stall clears. Unknown in reality:
      // the owner's session recovered at exactly 1.23x, which is our OWN old
      // pump ceiling — so Soniox was never observed to be the limiter, but its
      // true headroom is not something we can claim. Parameterized so the test
      // states honestly which conclusions depend on it.
      vendorRecoveredRate: number
    ) => {
      let queueMs = 0;
      let wireMs = 0; // hidden in the TLS buffer — vendor has NOT seen it
      let vendorMs = 0; // audio the vendor has processed
      let tapMs = 0;
      let deletedMs = 0;
      let peakLag = 0;
      let recoveredAfterS: number | null = null;

      for (let t = 0; t < 300; t += 1) {
        tapMs += 1_000;
        queueMs += 1_000;
        const overflow = Math.max(0, queueMs - queueCapMs);
        if (overflow > 0) {
          queueMs = queueCapMs;
          deletedMs += overflow;
          vendorMs += overflow; // dropped audio shifts the vendor clock 1:1, forever
        }
        const pushable = Math.min(
          queueMs,
          drainRate(queueMs) * 1_000,
          Math.max(0, socketCapMs - wireMs)
        );
        queueMs -= pushable;
        wireMs += pushable;

        const vendorCapacity = t >= 30 && t < 90 ? 250 : vendorRecoveredRate * 1_000; // the stall
        const consumed = Math.min(wireMs, vendorCapacity);
        wireMs -= consumed;
        vendorMs += consumed;

        const lagS = (tapMs - vendorMs) / 1_000;
        peakLag = Math.max(peakLag, lagS);
        if (t > 90 && lagS < 3 && recoveredAfterS === null) recoveredAfterS = t - 90;
      }
      return { peakLag, recoveredAfterS, deletedMs, finalLag: (tapMs - vendorMs) / 1_000 };
    };

    const shipped = (v: number) => run(() => 1.2, 30_000, 2_000, v); // hard 1.2x + 30s wire + 2s queue
    const fixed = (v: number) => run((q) => sonioxDrainRate(q * 32), 3_000, 60_000, v);

    // (A) Vendor has headroom (3x). This isolates OUR ceiling as the bug.
    const beforeA = shipped(3);
    const afterA = fixed(3);
    // Reproduces the owner's report: a >30s plateau. And note the shipped config
    // only ever comes back by DELETING audio — a dropped span advances Soniox's
    // audio-position clock 1:1, so the lag metric "heals" while the transcript
    // keeps holes and the speaker engine loses that evidence forever. Not recovery.
    expect(beforeA.peakLag).toBeGreaterThan(30);
    expect(beforeA.deletedMs).toBeGreaterThan(0);
    // With our artificial 1.2x ceiling removed, the backlog actually drains —
    // and it drains LOSSLESSLY, which is the whole point.
    expect(afterA.recoveredAfterS).not.toBeNull();
    expect(afterA.recoveredAfterS ?? Number.POSITIVE_INFINITY).toBeLessThan(30); // back to live in seconds
    expect(afterA.finalLag).toBeLessThan(3);
    expect(afterA.deletedMs).toBe(0);
    // NOTE: do NOT compare recovery times against `shipped`. It can post a lower
    // lag number precisely BECAUSE it deletes audio — dropping a span advances
    // Soniox's position clock, so the metric heals while the meeting loses those
    // seconds for good. A faster "recovery" bought that way is not a better one.

    // (B) The vendor itself is the limiter (1.5x). Honest bound: we cannot drain
    // faster than the vendor will accept, so recovery is slower and our 3x pump
    // does not help. What must STILL hold is that we never delete the meeting.
    const beforeB = shipped(1.5);
    const afterB = fixed(1.5);
    expect(afterB.deletedMs).toBe(0);
    expect(beforeB.deletedMs).toBeGreaterThan(0);
    expect(afterB.finalLag).toBeLessThan(3); // still drains back to live, just later
  });

  it('caps audio hidden in the upstream socket, the unrepayable lag floor', () => {
    // 30_000ms here was 30s of caption lag by construction (the plateau's main
    // term). Must stay well above the ~1.08s a healthy TLS socket idles at (a
    // tighter bound made the pump refuse every packet and DELETE audio).
    expect(maxHiddenWireAudioMs()).toBeLessThanOrEqual(3_000);
    expect(maxHiddenWireAudioMs()).toBeGreaterThan(1_100);
  });

  it('buffers a transient stall instead of deleting audio (deleted audio is unrecoverable)', () => {
    // A dropped byte shifts Soniox's audio-position clock 1:1 forever and is
    // lost speaker evidence — so absorb a multi-second stall in the queue.
    const queue = new SonioxPcmQueue();
    const oneSecond = Buffer.alloc(1_000 * 32);
    let dropped = 0;
    for (let i = 0; i < 45; i += 1) dropped += queue.push(oneSecond);
    expect(dropped).toBe(0); // the owner's ~45s stall absorbed, nothing deleted
  });

  it('coalesces six desktop 20ms frames into one official-example 120ms packet', () => {
    const queue = new SonioxPcmQueue();
    for (let i = 0; i < 5; i += 1) queue.push(Buffer.alloc(640, i));
    expect(queue.take()).toBeNull();
    queue.push(Buffer.alloc(640, 5));
    expect(queue.take()).toHaveLength(3_840);
    expect(queue.queuedBytes).toBe(0);
  });

  it('bounds the queue at sixty seconds, still dropping oldest audio past that', () => {
    // Raised 2s -> 60s for LUM-0107: at 2s a vendor stall overflowed and DELETED
    // audio, which shifts Soniox's audio-position clock 1:1 forever and destroys
    // speaker evidence. 60s absorbs the owner's ~45s stall losslessly; the pump
    // then drains it at 3x. Drop-oldest past the cap stays as a hard backstop.
    const queue = new SonioxPcmQueue();
    const overCap = 61_000 * 32;
    const cap = 60_000 * 32;
    expect(queue.push(Buffer.alloc(overCap, 1))).toBe(overCap - cap);
    expect(queue.queuedBytes).toBe(cap);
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
