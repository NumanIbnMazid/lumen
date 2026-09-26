import { EventEmitter } from 'node:events';
import { once } from 'node:events';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { type ClientOptions, WebSocket, WebSocketServer } from 'ws';
import { isAssemblyAiStreamingLanguage, openAssemblyAiUpstream } from './assemblyai-upstream.js';
import type { RelayDownFrame } from './live-relay.js';

class FakeSocket extends EventEmitter {
  readyState: number = WebSocket.OPEN;
  bufferedAmount = 0;
  sent: Array<Buffer | string> = [];
  sentAt: number[] = [];
  holdWrites = false;
  writeError: Error | undefined;
  callbacks: Array<(error?: Error) => void> = [];
  send(data: Buffer | string, _options: unknown, callback: (error?: Error) => void) {
    this.sent.push(Buffer.isBuffer(data) ? Buffer.from(data) : data);
    this.sentAt.push(Date.now());
    if (this.holdWrites) this.callbacks.push(callback);
    else callback(this.writeError);
  }
  close = vi.fn(() => {
    this.readyState = WebSocket.CLOSED;
  });
  terminate = vi.fn(() => {
    this.readyState = WebSocket.CLOSED;
  });
  message(value: unknown) {
    this.emit('message', Buffer.from(JSON.stringify(value)), false);
  }
}

function harness(diarizationEnabled = true, languageHints: string[] = []) {
  vi.useFakeTimers();
  const socket = new FakeSocket();
  const frames: RelayDownFrame[] = [];
  const onReady = vi.fn();
  const onClose = vi.fn();
  let address = '';
  let settings: ClientOptions | undefined;
  const upstream = openAssemblyAiUpstream(
    'synthetic-test-key',
    {
      onReady,
      onClose,
      onFrame: (frame) => frames.push(frame),
    },
    {
      diarizationEnabled,
      languageHints,
      webSocketFactory: (url, options) => {
        address = url;
        settings = options;
        return socket as unknown as WebSocket;
      },
    }
  );
  const begin = (speakerLabels = diarizationEnabled, model = 'universal-3-5-pro') =>
    socket.message({
      type: 'Begin',
      configuration: { model, speaker_labels: speakerLabels },
    });
  const tick = (ms = 0) => vi.advanceTimersByTimeAsync(ms);
  const finals = () => frames.filter((frame) => frame.t === 'final');
  const errors = () => frames.filter((frame) => frame.t === 'error');
  return {
    socket,
    upstream,
    frames,
    onReady,
    onClose,
    address,
    settings,
    begin,
    tick,
    finals,
    errors,
  };
}

const words = [
  { text: 'Hello', start: 0, end: 180, confidence: 0.9, speaker: 'A', word_is_final: true },
  { text: 'there.', start: 190, end: 400, confidence: 0.7, speaker: 'A', word_is_final: true },
];

function turn(overrides: Record<string, unknown> = {}) {
  return {
    type: 'Turn',
    turn_order: 0,
    transcript: 'Hello there.',
    words,
    end_of_turn: true,
    turn_is_formatted: true,
    speaker_label: 'A',
    ...overrides,
  };
}

afterEach(() => {
  vi.restoreAllMocks();
  vi.clearAllTimers();
  vi.useRealTimers();
});

describe('AssemblyAI managed upstream', () => {
  it('pins the protocol, keeps the key in Authorization, and waits for verified Begin', async () => {
    const h = harness(true, ['en', 'es']);
    const url = new URL(h.address);
    expect(url.origin).toBe('wss://streaming.assemblyai.com');
    expect(url.pathname).toBe('/v3/ws');
    expect(url.searchParams.get('speech_model')).toBe('universal-3-5-pro');
    expect(url.searchParams.get('encoding')).toBe('pcm_s16le');
    expect(url.searchParams.get('sample_rate')).toBe('16000');
    expect(url.searchParams.get('continuous_partials')).toBe('true');
    expect(url.searchParams.get('language_codes')).toBe('["en","es"]');
    expect(h.address).not.toContain('synthetic-test-key');
    expect(h.settings?.headers).toEqual({ Authorization: 'synthetic-test-key' });
    h.upstream.pushPcm(Buffer.alloc(1600, 1));
    await h.tick(50);
    expect(h.socket.sent).toEqual([]);
    expect(h.onReady).not.toHaveBeenCalled();
    h.begin();
    await h.tick();
    expect(h.onReady).toHaveBeenCalledOnce();
    expect(h.socket.sent).toEqual([Buffer.alloc(1600, 1)]);
    h.upstream.abort?.();
  });

  it('rejects unsupported languages and missing keys before opening any socket', () => {
    const factory = vi.fn();
    const hooks = { onReady: vi.fn(), onClose: vi.fn(), onFrame: vi.fn() };
    expect(() => openAssemblyAiUpstream('', hooks, { webSocketFactory: factory })).toThrow(
      'not configured'
    );
    expect(() =>
      openAssemblyAiUpstream('fixture', hooks, {
        languageHints: ['bn'],
        webSocketFactory: factory,
      })
    ).toThrow('does not support');
    expect(factory).not.toHaveBeenCalled();
    expect(isAssemblyAiStreamingLanguage('en')).toBe(true);
    expect(isAssemblyAiStreamingLanguage('bn')).toBe(false);
  });

  it.each(['model', 'speaker_labels'])('fails closed on mismatched Begin %s', (field) => {
    const h = harness();
    h.begin(field !== 'speaker_labels', field === 'model' ? 'other-model' : undefined);
    expect(h.onReady).not.toHaveBeenCalled();
    expect(h.errors()[0]?.code).toBe('assemblyai:configuration_mismatch');
    expect(h.onClose).toHaveBeenCalledOnce();
  });

  it('paces a lossless queue and drains a subpacket before one Terminate', async () => {
    const h = harness();
    const audio = Buffer.alloc(3278);
    for (let index = 0; index < audio.length; index++) audio[index] = index % 251;
    h.upstream.pushPcm(audio.subarray(0, 174));
    h.upstream.pushPcm(audio.subarray(174));
    h.begin();
    h.upstream.close();
    h.upstream.close();
    await h.tick();
    expect(h.socket.sent).toHaveLength(1);
    await h.tick(49);
    expect(h.socket.sent).toHaveLength(1);
    await h.tick(151);
    expect(Buffer.concat(h.socket.sent.filter(Buffer.isBuffer))).toEqual(audio);
    expect(h.socket.sent.at(-1)).toBe('{"type":"Terminate"}');
    expect(h.socket.sent.filter((item) => typeof item === 'string')).toHaveLength(1);
    expect(h.onClose).not.toHaveBeenCalled();
    h.socket.message({ type: 'Termination' });
    expect(h.frames.at(-1)).toMatchObject({
      t: 'complete',
      progress: { upstreamAudioSentMs: 102.4375, droppedAudioMs: 0, upstreamQueueMs: 0 },
    });
    expect(h.onClose).toHaveBeenCalledOnce();
    expect(h.socket.close).toHaveBeenCalledWith(1000);
  });

  it('replaces partials through unformatted final and commits only the formatted turn once', () => {
    const h = harness();
    h.begin();
    h.socket.message(turn({ transcript: 'Hello', end_of_turn: false, turn_is_formatted: false }));
    h.socket.message(turn({ transcript: 'hello there', turn_is_formatted: false }));
    expect(h.finals()).toEqual([]);
    expect(h.frames.filter((frame) => frame.t === 'partial').map((frame) => frame.text)).toEqual([
      'Hello',
      'hello there',
    ]);
    h.socket.message(turn());
    h.socket.message(turn());
    expect(h.finals()).toHaveLength(1);
    expect(h.finals()[0]).toMatchObject({
      sourceTurnId: 'assemblyai:0',
      text: 'Hello there.',
      speaker: 'A',
      startMs: 0,
      endMs: 400,
      lexicalEvidence: [
        { text: 'Hello', startMs: 0, endMs: 180, score: 0.9 },
        { text: 'there.', startMs: 190, endMs: 400, score: 0.7 },
      ],
    });
    expect(h.finals()[0]?.confidence).toBeCloseTo(0.8);
    h.upstream.abort?.();
  });

  it('splits word speakers and keeps PENDING or missing attribution unknown', () => {
    const h = harness();
    h.begin();
    h.socket.message(
      turn({
        transcript: 'One two three four',
        words: [
          { text: 'One', start: 0, end: 100, speaker: 'A' },
          { text: 'two', start: 100, end: 200, speaker: 'B' },
          { text: 'three', start: 200, end: 300, speaker: 'PENDING' },
          { text: 'four', start: 300, end: 400 },
        ],
      })
    );
    expect(h.finals().map(({ text, speaker }) => [text, speaker])).toEqual([
      ['One ', 'A'],
      ['two ', 'B'],
      ['three four', undefined],
    ]);
    expect(h.finals().map(({ boundaryReason }) => boundaryReason)).toEqual([
      'speaker_change',
      'speaker_change',
      'endpoint',
    ]);
    h.upstream.abort?.();
  });

  it.each([
    { text: '你好朋友再见', tokens: ['你好', '朋友', '再见'], slices: ['你好朋友', '再见'] },
    {
      text: 'Hello, there! Goodbye.',
      tokens: ['Hello', 'there', 'Goodbye'],
      slices: ['Hello, there! ', 'Goodbye.'],
    },
    {
      text: "I don't. Really?",
      tokens: ['I', "don't.", 'Really?'],
      slices: ["I don't. ", 'Really?'],
    },
    { text: 'Go, go, go!', tokens: ['Go', 'go', 'go'], slices: ['Go, go, ', 'go!'] },
    {
      text: ' نعم، بالتأكيد. شكرًا!',
      tokens: ['نعم', 'بالتأكيد', 'شكرًا'],
      slices: [' نعم، بالتأكيد. ', 'شكرًا!'],
    },
  ])('preserves exact formatted speaker slices in $text', ({ text, tokens, slices }) => {
    const h = harness();
    h.begin();
    h.socket.message(
      turn({
        transcript: text,
        words: tokens.map((text, index) => ({
          text,
          start: index * 100,
          end: (index + 1) * 100,
          speaker: index < 2 ? 'A' : 'B',
        })),
      })
    );
    expect(h.finals().map((frame) => frame.text)).toEqual(slices);
    expect(
      h
        .finals()
        .map((frame) => frame.text)
        .join('')
    ).toBe(text);
    expect(h.finals().map((frame) => frame.speaker)).toEqual(['A', 'B']);
    expect(
      h.finals().flatMap((frame) => frame.lexicalEvidence?.map((word) => word.text) ?? [])
    ).toEqual(tokens);
    h.upstream.abort?.();
  });

  it.each([
    { text: 'Hello omitted word. Goodbye.', tokens: ['Hello', 'word.', 'Goodbye.'] },
    { text: 'Go go go', tokens: ['Go', 'go'] },
    { text: 'I don’t agree.', tokens: ['I', "don't", 'agree.'] },
    { text: 'Hello!!! Goodbye', tokens: ['Hello', '!', 'Goodbye'] },
  ])(
    'withholds ownership when formatted text cannot be uniquely aligned: $text',
    ({ text, tokens }) => {
      const h = harness();
      h.begin();
      h.socket.message(
        turn({
          transcript: text,
          words: tokens.map((text, index) => ({
            text,
            start: index * 100,
            end: (index + 1) * 100,
            speaker: index === 0 ? 'A' : 'B',
          })),
        })
      );
      expect(h.finals()).toHaveLength(1);
      expect(h.finals()[0]?.text).toBe(text);
      expect(h.finals()[0]?.speaker).toBeUndefined();
      expect(h.finals()[0]?.lexicalEvidence).toHaveLength(tokens.length);
      expect(h.errors()).toEqual([]);
      h.upstream.abort?.();
    }
  );

  it('keeps up with real-time PCM when every timer callback is five milliseconds late', () => {
    const h = harness();
    h.begin();
    const schedule = globalThis.setTimeout;
    vi.spyOn(globalThis, 'setTimeout').mockImplementation((callback, delay, ...args) =>
      schedule(callback, (delay ?? 0) + 5, ...args)
    );
    for (let packet = 0; packet < 1200; packet++) {
      h.upstream.pushPcm(Buffer.alloc(3200, 5));
      vi.advanceTimersByTime(100);
    }
    h.upstream.close();
    vi.advanceTimersByTime(500);
    expect(h.errors()).toEqual([]);
    expect(
      Buffer.concat(h.socket.sent.filter(Buffer.isBuffer)).equals(Buffer.alloc(1200 * 3200, 5))
    ).toBe(true);
    expect(h.socket.sent.at(-1)).toBe('{"type":"Terminate"}');
    h.socket.message({ type: 'Termination' });
    expect(h.frames.at(-1)).toMatchObject({
      t: 'complete',
      progress: {
        upstreamAudioSentMs: 120_000,
        relayAudioReceivedMs: 120_000,
        droppedAudioMs: 0,
      },
    });
  });

  it('limits stall recovery to one packet of credit and rebases after an underrun', async () => {
    const h = harness();
    h.begin();
    h.upstream.pushPcm(Buffer.alloc(6400));
    await h.tick();
    h.socket.bufferedAmount = 2000;
    await h.tick(500);
    h.socket.bufferedAmount = 0;
    await h.tick(100);
    expect(h.socket.sent).toHaveLength(4);
    const [first, second, third] = h.socket.sentAt.slice(1);
    if (first === undefined || second === undefined || third === undefined)
      throw new Error('missing sends');
    expect(second - first).toBeLessThan(50);
    expect(third - first).toBeGreaterThanOrEqual(50);
    await h.tick(1000);
    h.upstream.pushPcm(Buffer.alloc(3200));
    await h.tick(100);
    const [afterIdle, next] = h.socket.sentAt.slice(4);
    if (afterIdle === undefined || next === undefined) throw new Error('missing sends after idle');
    expect(next - afterIdle).toBeGreaterThanOrEqual(50);
    h.upstream.abort?.();
  });

  it('suppresses vendor attribution in local diarization mode without losing lexical evidence', () => {
    const h = harness(false);
    h.begin();
    expect(new URL(h.address).searchParams.get('speaker_labels')).toBe('false');
    h.socket.message(turn({ words: [words[0], { ...words[1], speaker: 'B' }] }));
    expect(h.finals()).toHaveLength(1);
    expect(h.finals()[0]?.speaker).toBeUndefined();
    expect(h.finals()[0]?.lexicalEvidence).toHaveLength(2);
    h.upstream.abort?.();
  });

  it('delivers speaker corrections before completion, never as duplicate transcript finals', async () => {
    const h = harness();
    h.begin();
    h.socket.message(turn());
    h.upstream.close();
    await h.tick(1);
    h.socket.message({
      type: 'SpeakerRevision',
      revisions: [
        {
          turn_order: 0,
          speaker_label: 'B',
          words: words.map((word) => ({ ...word, speaker: 'B' })),
        },
      ],
    });
    expect(h.frames.at(-1)).toEqual({
      t: 'speaker_revision',
      sourceTurnId: 'assemblyai:0',
      segments: [
        { startMs: 0, endMs: 180, speaker: 'B' },
        { startMs: 190, endMs: 400, speaker: 'B' },
      ],
    });
    h.socket.message({ type: 'Termination' });
    expect(h.frames.map((frame) => frame.t)).toEqual(['final', 'speaker_revision', 'complete']);
    expect(h.errors()).toEqual([]);
  });

  it('holds a shutdown revision for the current partial until its final timing arrives', async () => {
    const h = harness();
    h.begin();
    h.socket.message(
      turn({
        end_of_turn: false,
        words: words.map((word) => ({ ...word, start: word.start + 20, end: word.end + 40 })),
      })
    );
    h.upstream.close();
    await h.tick(1);
    h.socket.message({
      type: 'SpeakerRevision',
      revisions: [{ turn_order: 0, words: words.map((word) => ({ ...word, speaker: 'B' })) }],
    });
    expect(h.errors()).toEqual([]);
    expect(h.finals()).toEqual([]);
    expect(h.frames.some((frame) => frame.t === 'speaker_revision')).toBe(false);
    h.socket.message(turn());
    h.socket.message({ type: 'Termination' });
    expect(h.frames.map((frame) => frame.t)).toEqual([
      'partial',
      'final',
      'speaker_revision',
      'complete',
    ]);
    expect(h.finals()[0]?.lexicalEvidence?.[0]?.startMs).toBe(0);
    expect(h.frames.find((frame) => frame.t === 'speaker_revision')).toMatchObject({
      sourceTurnId: 'assemblyai:0',
      segments: [
        { startMs: 0, endMs: 180, speaker: 'B' },
        { startMs: 190, endMs: 400, speaker: 'B' },
      ],
    });
  });

  it('rejects a buffered revision if the final text or timing does not match', async () => {
    const h = harness();
    h.begin();
    h.socket.message(turn({ end_of_turn: false }));
    h.upstream.close();
    await h.tick(1);
    h.socket.message({
      type: 'SpeakerRevision',
      revisions: [{ turn_order: 0, words: words.map((word) => ({ ...word, speaker: 'B' })) }],
    });
    h.socket.message(turn({ words: words.map((word) => ({ ...word, end: word.end + 1 })) }));
    expect(h.errors()[0]?.code).toBe('assemblyai:invalid_revision');
    expect(h.finals()).toEqual([]);
  });

  it('does not promote a partial from revision metadata if the final never arrives', async () => {
    const h = harness();
    h.begin();
    h.socket.message(turn({ end_of_turn: false }));
    h.upstream.close();
    await h.tick(1);
    h.socket.message({ type: 'SpeakerRevision', revisions: [{ turn_order: 0, words }] });
    h.socket.message({ type: 'Termination' });
    expect(h.errors()[0]?.code).toBe('assemblyai:premature_termination');
    expect(h.finals()).toEqual([]);
  });

  it('allows label-only duplicate finals as corrections and rejects changed finalized text', () => {
    const h = harness();
    h.begin();
    h.socket.message(turn());
    h.socket.message(turn({ words: words.map((word) => ({ ...word, speaker: 'B' })) }));
    expect(h.frames.map((frame) => frame.t)).toEqual(['final', 'speaker_revision']);
    h.socket.message(turn({ transcript: 'Changed text.' }));
    expect(h.errors()[0]?.code).toBe('assemblyai:conflicting_final');
    expect(h.finals()).toHaveLength(1);
  });

  it.each(['text', 'timing', 'count', 'unknown_turn'])(
    'rejects invalid %s revision without altering text',
    async (kind) => {
      const h = harness();
      h.begin();
      h.socket.message(turn());
      h.upstream.close();
      await h.tick(1);
      const revised = words.map((word) => ({ ...word, speaker: 'B' }));
      const first = revised[0];
      if (!first) throw new Error('missing fixture word');
      if (kind === 'text') first.text = 'Altered';
      if (kind === 'timing') first.start = 1;
      if (kind === 'count') revised.pop();
      h.socket.message({
        type: 'SpeakerRevision',
        revisions: [
          {
            turn_order: kind === 'unknown_turn' ? 99 : 0,
            words: revised,
          },
        ],
      });
      expect(h.errors()[0]?.code).toBe('assemblyai:invalid_revision');
      expect(h.frames.some((frame) => frame.t === 'speaker_revision')).toBe(false);
      expect(h.finals()).toHaveLength(1);
    }
  );

  it.each(['json', 'utf8', 'binary', 'oversized', 'array'])('fails safely on %s input', (kind) => {
    const h = harness();
    h.begin();
    const payload =
      kind === 'utf8'
        ? Buffer.from([0xff])
        : kind === 'oversized'
          ? Buffer.alloc(1024 * 1024 + 1)
          : Buffer.from(kind === 'array' ? '[]' : '{"type":');
    h.socket.emit('message', payload, kind === 'binary');
    expect(h.errors()[0]?.code).toBe('assemblyai:invalid_message');
    expect(h.onClose).toHaveBeenCalledOnce();
  });

  it.each(['negative', 'reversed', 'missing', 'too_many', 'long_word'])(
    'does not silently truncate %s lexical evidence',
    (kind) => {
      const h = harness();
      h.begin();
      const invalidWords =
        kind === 'missing'
          ? undefined
          : kind === 'too_many'
            ? Array(513).fill(words[0])
            : [
                {
                  ...words[0],
                  start: kind === 'negative' ? -1 : 0,
                  end: kind === 'reversed' ? -1 : 180,
                  text: kind === 'long_word' ? 'x'.repeat(129) : 'Hello',
                },
              ];
      h.socket.message(turn({ words: invalidWords }));
      expect(h.errors()[0]?.code).toBe('assemblyai:invalid_words');
      expect(h.finals()).toEqual([]);
    }
  );

  it('rejects nonempty finals with no real word timing', () => {
    const h = harness();
    h.begin();
    h.socket.message(turn({ words: [] }));
    expect(h.errors()[0]?.code).toBe('assemblyai:missing_final_timing');
  });

  it('bounds retained transcript content and reports capacity without truncating a turn', () => {
    const h = harness();
    h.begin();
    for (let order = 0; order < 130 && !h.errors().length; order++) {
      h.socket.message(turn({ turn_order: order, transcript: 'x'.repeat(65_536) }));
    }
    expect(h.errors()[0]?.code).toBe('assemblyai:session_capacity');
    expect(h.finals().length).toBeGreaterThan(100);
    expect(h.finals().every((frame) => frame.text.length === 65_536)).toBe(true);
  });

  it('does not invent confidence or attribution when the vendor cannot supply them', () => {
    const h = harness();
    h.begin();
    h.socket.message(
      turn({
        speaker_label: 'PENDING',
        words: words.map((word) => ({
          ...word,
          confidence: 2,
          speaker: 'UNKNOWN',
        })),
      })
    );
    expect(h.finals()[0]?.speaker).toBeUndefined();
    expect(h.finals()[0]?.confidence).toBeUndefined();
    expect(h.finals()[0]?.lexicalEvidence?.every((word) => word.score === undefined)).toBe(true);
    h.upstream.abort?.();
  });

  it('can clear a previously known label during final refinement', async () => {
    const h = harness();
    h.begin();
    h.socket.message(turn());
    h.upstream.close();
    await h.tick(1);
    h.socket.message({
      type: 'SpeakerRevision',
      revisions: [
        {
          turn_order: 0,
          words: words.map((word) => ({ ...word, speaker: 'PENDING' })),
        },
      ],
    });
    expect(h.frames.at(-1)).toEqual({
      t: 'speaker_revision',
      sourceTurnId: 'assemblyai:0',
      segments: [
        { startMs: 0, endMs: 180 },
        { startMs: 190, endMs: 400 },
      ],
    });
    h.socket.message({ type: 'Termination' });
  });

  it('rejects revisions before Terminate and transcript messages before Begin', () => {
    const h = harness();
    h.socket.message(turn());
    expect(h.errors()[0]?.code).toBe('assemblyai:message_before_begin');
    const other = harness();
    other.begin();
    other.socket.message({ type: 'SpeakerRevision', revisions: [] });
    expect(other.errors()[0]?.code).toBe('assemblyai:invalid_revision');
  });

  it('stops accepting PCM once graceful shutdown has started', () => {
    const h = harness();
    h.begin();
    h.upstream.close();
    h.upstream.pushPcm(Buffer.alloc(2));
    expect(h.errors()[0]?.code).toBe('assemblyai:audio_after_stop');
    expect(h.socket.sent).toEqual([]);
  });

  it('fails visibly if a turn is abandoned or stop omits its final', async () => {
    const h = harness();
    h.begin();
    h.socket.message(turn({ end_of_turn: false, turn_is_formatted: false }));
    h.upstream.close();
    await h.tick(1);
    h.socket.message({ type: 'Termination' });
    expect(h.errors()[0]?.code).toBe('assemblyai:premature_termination');
    expect(h.frames.some((frame) => frame.t === 'complete')).toBe(false);
    const other = harness();
    other.begin();
    other.socket.message(turn({ end_of_turn: false, turn_is_formatted: false }));
    other.socket.message(turn({ turn_order: 1 }));
    expect(other.errors()[0]?.code).toBe('assemblyai:unfinished_turn');
  });

  it('bounds PCM backlog without dropping a slice and forbids misaligned samples', () => {
    const h = harness();
    h.upstream.pushPcm(Buffer.alloc(160_000));
    h.upstream.pushPcm(Buffer.alloc(2));
    expect(h.errors()[0]?.code).toBe('assemblyai:audio_backpressure');
    expect(h.socket.sent).toEqual([]);
    const other = harness();
    other.upstream.pushPcm(Buffer.alloc(1));
    expect(other.errors()[0]?.code).toBe('assemblyai:invalid_pcm');
  });

  it('retains every queued packet across temporary socket backpressure', async () => {
    const h = harness();
    h.begin();
    h.socket.bufferedAmount = 2000;
    h.upstream.pushPcm(Buffer.alloc(3200, 7));
    await h.tick(200);
    expect(h.socket.sent).toEqual([]);
    h.socket.bufferedAmount = 0;
    await h.tick(150);
    expect(Buffer.concat(h.socket.sent.filter(Buffer.isBuffer))).toEqual(Buffer.alloc(3200, 7));
    h.upstream.abort?.();
  });

  it.each(['callback', 'buffer'])('bounds stalled %s writes', async (kind) => {
    const h = harness();
    h.begin();
    if (kind === 'callback') h.socket.holdWrites = true;
    else h.socket.bufferedAmount = 2000;
    h.upstream.pushPcm(Buffer.alloc(3200));
    await h.tick(5100);
    expect(h.errors()[0]?.code).toBe('assemblyai:send_timeout');
    for (const callback of h.socket.callbacks) callback();
    expect(h.onClose).toHaveBeenCalledOnce();
  });

  it('does not report completion while a PCM write is in flight', async () => {
    const h = harness();
    h.begin();
    h.socket.holdWrites = true;
    h.upstream.pushPcm(Buffer.alloc(1600));
    h.upstream.close();
    await h.tick();
    expect(h.socket.sent).toHaveLength(1);
    h.socket.message({ type: 'Termination' });
    expect(h.errors()[0]?.code).toBe('assemblyai:premature_termination');
  });

  it('bounds Begin and termination waits and cleans all owned timers', async () => {
    const h = harness();
    await h.tick(10_000);
    expect(h.errors()[0]?.code).toBe('assemblyai:begin_timeout');
    expect(vi.getTimerCount()).toBe(0);
    const other = harness();
    other.begin();
    other.upstream.close();
    await other.tick(15_000);
    expect(other.errors()[0]?.code).toBe('assemblyai:drain_timeout');
    expect(vi.getTimerCount()).toBe(0);
  });

  it('aborts immediately on downstream disconnect and handles later callbacks once', () => {
    const h = harness();
    h.begin();
    h.upstream.abort?.();
    h.socket.emit('error', new Error('sensitive payload'));
    h.socket.emit('close', 1006);
    h.socket.message(turn());
    h.upstream.close();
    expect(h.onClose).toHaveBeenCalledOnce();
    expect(h.socket.terminate).toHaveBeenCalledOnce();
    expect(h.frames).toEqual([]);
    expect(vi.getTimerCount()).toBe(0);
  });

  it.each(['error', 'close', 'write'])(
    'redacts %s failures and never reports graceful completion',
    async (kind) => {
      const h = harness();
      h.begin();
      if (kind === 'write') {
        h.socket.writeError = new Error('synthetic-test-key transcript');
        h.upstream.pushPcm(Buffer.alloc(1600));
        await h.tick();
      } else h.socket.emit(kind, new Error('synthetic-test-key transcript'));
      expect(h.errors()).toHaveLength(1);
      expect(JSON.stringify(h.frames)).not.toContain('synthetic-test-key');
      expect(h.frames.some((frame) => frame.t === 'complete')).toBe(false);
    }
  );

  it('exchanges binary audio and drains final revision over a real loopback WebSocket', async () => {
    const server = new WebSocketServer({ port: 0, host: '127.0.0.1' });
    await once(server, 'listening');
    const address = server.address();
    if (!address || typeof address === 'string') throw new Error('missing loopback address');
    const frames: RelayDownFrame[] = [];
    const audio: Buffer[] = [];
    let closed: () => void = () => {};
    const done = new Promise<void>((resolve) => {
      closed = resolve;
    });
    server.on('connection', (socket, request) => {
      expect(request.headers.authorization).toBe('loopback-fixture');
      socket.send(
        JSON.stringify({
          type: 'Begin',
          configuration: {
            model: 'universal-3-5-pro',
            speaker_labels: true,
          },
        })
      );
      socket.on('message', (data, binary) => {
        if (binary) audio.push(Buffer.from(data as Buffer));
        else {
          expect(JSON.parse(data.toString())).toEqual({ type: 'Terminate' });
          socket.send(JSON.stringify(turn()));
          socket.send(
            JSON.stringify({
              type: 'SpeakerRevision',
              revisions: [
                {
                  turn_order: 0,
                  words: words.map((word) => ({ ...word, speaker: 'B' })),
                },
              ],
            })
          );
          socket.send(JSON.stringify({ type: 'Termination' }));
        }
      });
    });
    const upstream = openAssemblyAiUpstream(
      'loopback-fixture',
      {
        onReady: () => {
          upstream.pushPcm(Buffer.alloc(1602, 3));
          upstream.close();
        },
        onFrame: (frame) => frames.push(frame),
        onClose: closed,
      },
      {
        webSocketFactory: (_url, options) =>
          new WebSocket(`ws://127.0.0.1:${address.port}`, options),
      }
    );
    try {
      await done;
      expect(Buffer.concat(audio)).toEqual(Buffer.alloc(1602, 3));
      expect(frames.map((frame) => frame.t)).toEqual(['final', 'speaker_revision', 'complete']);
    } finally {
      upstream.abort?.();
      for (const client of server.clients) client.terminate();
      await new Promise<void>((resolve, reject) =>
        server.close((error) => (error ? reject(error) : resolve()))
      );
    }
  });
});
