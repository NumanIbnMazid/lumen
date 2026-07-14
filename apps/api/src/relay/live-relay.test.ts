import { describe, expect, it } from 'vitest';
import {
  JtiGuard,
  SonioxPcmQueue,
  SonioxProgressTracker,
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

describe('vendor in-flight gate — LUM-0107 (reproduced live 2026-07-15)', () => {
  it('reports nothing to gate on until Soniox first reports its clock', () => {
    const t = new SonioxProgressTracker();
    t.noteAudioSent(10_000 * 32);
    // No vendor clock yet => null, so the pump must NOT stall at session start.
    expect(t.vendorInflightMs()).toBeNull();
  });

  it('measures audio buried inside the vendor from its OWN clock', () => {
    const t = new SonioxProgressTracker();
    t.noteAudioSent(100_000 * 32); // we handed Soniox 100s
    t.noteProgress(74_000, 78_000); // it has processed 78s
    expect(t.vendorInflightMs()).toBe(22_000); // 22s stuck inside the vendor
  });

  it('never reports negative in-flight, even if the vendor clock outruns our counter', () => {
    // Before the fix, `sent` was counted in the ws.send CALLBACK, so an event-loop
    // stall froze it while Soniox kept reporting progress — printing a physically
    // impossible NEGATIVE backlog (the vendor cannot process audio we never sent).
    const t = new SonioxProgressTracker();
    t.noteAudioSent(50_000 * 32);
    t.noteProgress(52_000, 56_000);
    expect(t.vendorInflightMs()).toBe(0);
  });
});

describe('Soniox serialized upstream audio queue', () => {
  it('uses bounded adaptive catch-up only when the relay queue is falling behind', () => {
    expect(sonioxPumpPolicy(120 * 32)).toEqual({ intervalMs: 100, maxBurstPackets: 3 });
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

  it('holds a long stall instead of deleting audio, but the bound is still hard', () => {
    // 2s -> 60s (LUM-0107). The pump now refuses to bury audio in the vendor, so a
    // stall parks the backlog here — where it must be HELD, not deleted. Dropping
    // shifts Soniox's position clock 1:1 forever and loses speaker evidence.
    const queue = new SonioxPcmQueue();
    const fortyFiveSeconds = Buffer.alloc(45_000 * 32, 1);
    expect(queue.push(fortyFiveSeconds)).toBe(0); // absorbed, nothing deleted
    // Past the cap, oldest audio still goes — the bound remains hard.
    const q2 = new SonioxPcmQueue();
    expect(q2.push(Buffer.alloc(61_000 * 32, 1))).toBe(1_000 * 32);
    expect(q2.queuedBytes).toBe(60_000 * 32);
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
