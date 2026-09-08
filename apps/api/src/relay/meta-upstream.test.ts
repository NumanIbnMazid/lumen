import { EventEmitter } from 'node:events';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { WebSocket } from 'ws';
import type { RelayDownFrame } from './live-relay.js';
import { MetaTurnParser, openMetaUpstream } from './meta-upstream.js';

const start = (turnId: number, audioProcessedMs: number) => ({
  type: 'speechStart',
  turnId,
  audioProcessedMs,
});
const end = (turnId: number, audioProcessedMs: number) => ({
  type: 'speechEnd',
  turnId,
  audioProcessedMs,
});
const complete = (turnId: number, audioProcessedMs: number, transcript: string) => ({
  type: 'speechComplete',
  turnId,
  audioProcessedMs,
  transcript,
});

describe('Muse turn ownership', () => {
  it('keeps delayed completion attached to its original turn and emits in speech order', () => {
    const p = new MetaTurnParser(false);
    p.accept(start(9, 100));
    p.accept(end(9, 500));
    p.accept(start(2, 600));
    expect(
      p.accept({
        type: 'transcript',
        transcript: 'second partial',
        final: true,
        audioProcessedMs: 800,
      })
    ).toEqual([
      { t: 'partial', sourceTurnId: 'meta:2', text: 'second partial', startMs: 600, endMs: 800 },
    ]);
    p.accept(end(2, 900));
    expect(p.accept(complete(2, 1000, 'second'))).toEqual([]);
    expect(p.accept(complete(9, 1100, 'first'))).toEqual([
      {
        t: 'final',
        sourceTurnId: 'meta:9',
        text: 'first',
        startMs: 100,
        endMs: 500,
        boundaryReason: 'endpoint',
      },
      {
        t: 'final',
        sourceTurnId: 'meta:2',
        text: 'second',
        startMs: 600,
        endMs: 900,
        boundaryReason: 'endpoint',
      },
    ]);
    expect(p.accept(complete(9, 1200, 'first'))).toEqual([]);
    expect(() => p.complete()).not.toThrow();
  });

  it('uses backward label spans and refuses one name for a mixed turn', () => {
    const p = new MetaTurnParser(true);
    p.accept(start(1, 0));
    p.accept({ type: 'speaker', label: 'A', audioProcessedMs: 400 });
    p.accept({ type: 'speaker', label: 'B', audioProcessedMs: 800 });
    p.accept(end(1, 800));
    const [frame] = p.accept(complete(1, 900, 'mixed turn'));
    expect(frame).not.toHaveProperty('speaker');
    expect(frame).not.toHaveProperty('lexicalEvidence');
    expect(frame).not.toHaveProperty('confidence');
    expect(frame).toHaveProperty('speakerSegments', [
      { startMs: 0, endMs: 400, speaker: 'A' },
      { startMs: 400, endMs: 800, speaker: 'B' },
    ]);
  });

  it('preserves documented speaker spans without inventing ownership of an unlabelled tail', () => {
    const p = new MetaTurnParser(true);
    p.accept(start(1, 0));
    p.accept({ type: 'speaker', label: 'A', audioProcessedMs: 2480 });
    p.accept({ type: 'speaker', label: 'A', audioProcessedMs: 3520 });
    p.accept(end(1, 3600));
    expect(p.accept(complete(1, 3700, 'a completed turn'))).toEqual([
      {
        t: 'final',
        sourceTurnId: 'meta:1',
        text: 'a completed turn',
        startMs: 0,
        endMs: 3600,
        boundaryReason: 'endpoint',
        speakerSegments: [
          { startMs: 0, endMs: 3520, speaker: 'A' },
          { startMs: 3520, endMs: 3600 },
        ],
      },
    ]);
  });

  it('applies a late speaker label without duplicating final text', () => {
    const p = new MetaTurnParser(true);
    p.accept(start(1, 100));
    p.accept(end(1, 800));
    expect(p.accept(complete(1, 900, 'one turn'))[0]).not.toHaveProperty('speaker');
    expect(p.accept({ type: 'speaker', label: 'A', audioProcessedMs: 900 })).toEqual([
      {
        t: 'speaker_revision',
        sourceTurnId: 'meta:1',
        segments: [{ startMs: 100, endMs: 800, speaker: 'A' }],
      },
    ]);
  });

  it('keeps local mode independent of provider identity and rejects missing finals', () => {
    const p = new MetaTurnParser(false);
    p.accept(start(1, 0));
    expect(p.accept({ type: 'speaker', label: 'A', audioProcessedMs: 500 })).toEqual([]);
    expect(() => p.complete()).toThrow('incomplete_turns');
    expect(p.accept(complete(1, 500, 'local voice'))[0]).not.toHaveProperty('speaker');
  });

  it('rejects conflicting, malformed and unbounded evidence instead of corrupting a turn', () => {
    const p = new MetaTurnParser(true);
    expect(() => p.accept(start(1, -1))).toThrow('invalid_timestamp');
    p.accept(start(1, 100));
    expect(() => p.accept(start(1, 200))).toThrow('invalid_turn_start');
    expect(() => p.accept(end(1, 50))).toThrow('invalid_turn_end');
    expect(() => p.accept(complete(5, 300, 'missing'))).toThrow('unknown_turn');
    p.accept(complete(1, 300, 'final'));
    expect(() => p.accept(complete(1, 300, 'changed'))).toThrow('conflicting_final');
    expect(() =>
      p.accept({ type: 'transcript', transcript: 'a'.repeat(65537), audioProcessedMs: 400 })
    ).toThrow('invalid_transcript');
    expect(p.accept({ type: 'futureEvent' })).toEqual([]);
  });

  it('bounds retained final text across many otherwise valid turns', () => {
    const parser = new MetaTurnParser(false);
    for (let id = 0; id < 64; id++) {
      parser.accept(start(id, id * 100));
      parser.accept(complete(id, id * 100 + 50, 'x'.repeat(65536)));
    }
    parser.accept(start(64, 6400));
    expect(() => parser.accept(complete(64, 6450, 'x'))).toThrow('transcript_history_limit');
  });

  it('bounds retained speaker spans across completed turns', () => {
    const parser = new MetaTurnParser(true);
    for (let id = 0; id < 40; id++) {
      parser.accept(start(id, id * 1000));
      for (let span = 1; span <= 500; span++)
        parser.accept({ type: 'speaker', label: 'A', audioProcessedMs: id * 1000 + span });
      parser.accept(complete(id, id * 1000 + 500, 'fixture'));
    }
    parser.accept(start(40, 40000));
    expect(() => parser.accept({ type: 'speaker', label: 'A', audioProcessedMs: 40001 })).toThrow(
      'speaker_history_limit'
    );
  });
});

class Socket extends EventEmitter {
  readyState = WebSocket.OPEN;
  bufferedAmount = 0;
  sent: Array<string | Buffer> = [];
  terminate = vi.fn();
  send(data: string | Buffer, options: unknown, callback?: (error?: Error) => void) {
    this.sent.push(data);
    (typeof options === 'function' ? options : callback)?.();
  }
  message(value: unknown) {
    this.emit('message', Buffer.from(JSON.stringify(value)), false);
  }
}

describe('Muse relay transport', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    vi.useRealTimers();
  });
  function setup(diarization = true) {
    if (!vi.isFakeTimers()) vi.useFakeTimers();
    const socket = new Socket();
    const frames: RelayDownFrame[] = [];
    const ready = vi.fn();
    const closed = vi.fn();
    const connect = vi.fn(() => socket as unknown as WebSocket);
    const upstream = openMetaUpstream(
      'test-master',
      { onReady: ready, onFrame: (frame) => frames.push(frame), onClose: closed },
      { diarization, connect }
    );
    return { socket, frames, ready, closed, connect, upstream };
  }

  it('authenticates only in the pinned handshake, waits for ready and drains all PCM before endStream', () => {
    const { socket, frames, ready, closed, connect, upstream } = setup();
    expect(connect).toHaveBeenCalledWith('wss://api.meta.ai/v1/asr/realtime');
    socket.emit('open');
    expect(JSON.parse(socket.sent[0] as string)).toMatchObject({
      authorization: { accessToken: 'Bearer test-master' },
      mode: 'DIARIZATION',
      audioEncoding: 'PCM_16KHZ',
    });
    upstream.pushPcm(Buffer.alloc(3200, 3));
    vi.advanceTimersByTime(100);
    expect(socket.sent).toHaveLength(1);
    socket.message({ sessionId: 'synthetic' });
    expect(ready).toHaveBeenCalledOnce();
    upstream.close();
    vi.advanceTimersByTime(200);
    expect(Buffer.concat(socket.sent.filter(Buffer.isBuffer))).toEqual(Buffer.alloc(3200, 3));
    expect(socket.sent.at(-1)).toBe('{"type":"endStream"}');
    socket.emit('close', 1000);
    expect(frames).toEqual([{ t: 'complete' }]);
    expect(closed).toHaveBeenCalledOnce();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('reports timeout, backlog and early close rather than a successful empty session', () => {
    const timed = setup(false);
    timed.socket.emit('open');
    expect(JSON.parse(timed.socket.sent[0] as string).mode).toBe('ENDPOINTING');
    vi.advanceTimersByTime(10000);
    expect(timed.frames).toContainEqual(
      expect.objectContaining({ t: 'error', code: 'meta:handshake_timeout' })
    );
    const queued = setup();
    queued.upstream.pushPcm(Buffer.alloc(128002));
    expect(queued.frames).toContainEqual(
      expect.objectContaining({ code: 'meta:audio_backlog_limit' })
    );
    const early = setup();
    early.socket.emit('close', 1000);
    expect(early.frames).toContainEqual(expect.objectContaining({ code: 'meta:unexpected_close' }));
  });

  it('aborts immediately on downstream disconnect and never forwards provider error text', () => {
    const a = setup();
    a.upstream.abort?.();
    expect(a.socket.terminate).toHaveBeenCalledOnce();
    expect(a.frames).toEqual([]);
    const b = setup();
    b.socket.message({ sessionId: 'synthetic' });
    b.socket.message({ type: 'error', message: 'test-master private payload' });
    vi.advanceTimersByTime(1000);
    expect(JSON.stringify(b.frames)).not.toContain('test-master');
    expect(vi.getTimerCount()).toBe(0);
  });

  it('terminates a stalled audio write and releases all timers', () => {
    const { socket, upstream, frames } = setup();
    socket.message({ sessionId: 'synthetic' });
    socket.send = vi.fn();
    upstream.pushPcm(Buffer.alloc(2560));
    vi.advanceTimersByTime(5010);
    expect(frames).toContainEqual(expect.objectContaining({ code: 'meta:audio_send_timeout' }));
    expect(socket.terminate).toHaveBeenCalledOnce();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('maintains real-time throughput despite timer jitter for a full minute', () => {
    vi.useFakeTimers();
    const interval = globalThis.setInterval;
    vi.spyOn(globalThis, 'setInterval').mockImplementation(((callback: () => void) =>
      interval(callback, 11)) as typeof setInterval);
    const { socket, frames, upstream } = setup();
    socket.emit('open');
    socket.message({ sessionId: 'synthetic' });
    for (let elapsed = 0; elapsed < 60_000; elapsed += 20) {
      upstream.pushPcm(Buffer.alloc(640));
      vi.advanceTimersByTime(20);
    }
    upstream.close();
    vi.advanceTimersByTime(200);
    expect(frames).toEqual([]);
    expect(Buffer.concat(socket.sent.filter(Buffer.isBuffer))).toHaveLength(60_000 * 32);
    expect(socket.sent.at(-1)).toBe('{"type":"endStream"}');
    socket.emit('close', 1000);
    expect(frames).toEqual([{ t: 'complete' }]);
  });

  it('paces a startup backlog and limits catch-up after a clock stall', () => {
    const { socket, frames, upstream } = setup();
    upstream.pushPcm(Buffer.alloc(32_000));
    socket.emit('open');
    socket.message({ sessionId: 'synthetic' });
    vi.advanceTimersByTime(10);
    expect(socket.sent.filter(Buffer.isBuffer)).toHaveLength(1);
    vi.setSystemTime(Date.now() + 500);
    vi.advanceTimersByTime(20);
    expect(socket.sent.filter(Buffer.isBuffer).length).toBeLessThanOrEqual(3);
    upstream.close();
    vi.advanceTimersByTime(2000);
    expect(Buffer.concat(socket.sent.filter(Buffer.isBuffer))).toHaveLength(32_000);
    socket.emit('close', 1000);
    expect(frames).toEqual([{ t: 'complete' }]);
  });

  it.each([
    [1008, 'request_rejected'],
    [1011, 'backend_error'],
    [1013, 'rate_limited'],
  ])('preserves sanitized close classification %s after a provider error', (code, category) => {
    const { socket, frames } = setup();
    socket.message({ sessionId: 'synthetic' });
    socket.message({ type: 'error', message: 'private vendor details' });
    expect(frames).toEqual([]);
    socket.emit('close', code);
    expect(frames).toEqual([
      { t: 'error', code: `meta:${category}`, message: `Muse transcription failed (${category}).` },
    ]);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('sends an explicit language name and rejects unsupported selections', () => {
    const socket = new Socket();
    const hooks = { onReady: vi.fn(), onClose: vi.fn(), onFrame: vi.fn() };
    const upstream = openMetaUpstream('test-master', hooks, {
      language: 'bn',
      connect: () => socket as unknown as WebSocket,
    });
    socket.emit('open');
    expect(JSON.parse(socket.sent[0] as string).languageBias).toEqual(['Bengali']);
    upstream.abort?.();
    expect(() => openMetaUpstream('test-master', hooks, { language: 'invalid' })).toThrow(
      'unsupported_meta_language'
    );
  });
});
