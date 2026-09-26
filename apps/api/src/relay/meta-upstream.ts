import { WebSocket } from 'ws';
import type { RelayDownFrame, RelayUpstream, RelayUpstreamHooks } from './live-relay.js';

const META_URL = 'wss://api.meta.ai/v1/asr/realtime';
const BYTES_PER_MS = 32;
const FRAME_BYTES = 80 * BYTES_PER_MS;
const MAX_QUEUE_BYTES = 4_000 * BYTES_PER_MS;
const MAX_TURNS = 20_000;
const MAX_PENDING_TURNS = 128;
const MAX_TEXT_BYTES = 64 * 1024;
const MAX_RETAINED_TEXT_BYTES = 4 * 1024 * 1024;
const MAX_RETAINED_SPANS = 20_000;
const LANGUAGE_NAMES: Readonly<Record<string, string>> = {
  en: 'English',
  bn: 'Bengali',
  hi: 'Hindi',
  ar: 'Arabic',
  es: 'Spanish',
  fr: 'French',
  de: 'German',
};

export function isMetaStreamingLanguage(code: string): boolean {
  return Object.hasOwn(LANGUAGE_NAMES, code);
}

type SpeakerSpan = { startMs: number; endMs: number; label?: string | undefined };
type Turn = {
  id: number;
  startMs: number;
  endMs?: number;
  text?: string;
  emitted: boolean;
  speaker?: string | undefined;
  spans: SpeakerSpan[];
};

function time(value: unknown): number {
  if (!Number.isSafeInteger(value) || (value as number) < 0) throw new Error('invalid_timestamp');
  return value as number;
}

function turnId(value: unknown): number {
  if (
    !Number.isInteger(value) ||
    (value as number) < -2_147_483_648 ||
    (value as number) > 2_147_483_647
  )
    throw new Error('invalid_turn');
  return value as number;
}

function text(value: unknown): string {
  if (typeof value !== 'string' || Buffer.byteLength(value) > MAX_TEXT_BYTES)
    throw new Error('invalid_transcript');
  return value;
}

function label(value: unknown): string | undefined {
  return typeof value === 'string' && /^[A-Z]{1,3}$/.test(value) ? value : undefined;
}

/** Muse supplies approximate turn clocks, not word timestamps or voiceprints. */
export class MetaTurnParser {
  private readonly turns = new Map<number, Turn>();
  private readonly pending: Turn[] = [];
  private current?: Turn;
  private speakerCursor?: number;
  private lastStart = -1;
  private retainedTextBytes = 0;
  private retainedSpans = 0;

  constructor(private readonly diarization: boolean) {}

  accept(message: Record<string, unknown>): RelayDownFrame[] {
    const frames: RelayDownFrame[] = [];
    switch (message.type) {
      case 'speechStart': {
        const id = turnId(message.turnId);
        const startMs = time(message.audioProcessedMs);
        if (this.turns.has(id) || startMs < this.lastStart) throw new Error('invalid_turn_start');
        if (this.turns.size >= MAX_TURNS || this.pending.length >= MAX_PENDING_TURNS)
          throw new Error('turn_limit');
        this.current = { id, startMs, emitted: false, spans: [] };
        this.turns.set(id, this.current);
        this.pending.push(this.current);
        this.speakerCursor = startMs;
        this.lastStart = startMs;
        break;
      }
      case 'transcript': {
        const content = text(message.transcript);
        const endMs = time(message.audioProcessedMs);
        if (!this.current || endMs < this.current.startMs) throw new Error('partial_without_turn');
        if (!this.current.emitted && content.trim())
          frames.push({
            t: 'partial',
            sourceTurnId: `meta:${this.current.id}`,
            text: content,
            startMs: this.current.startMs,
            endMs,
          });
        break;
      }
      case 'speechEnd': {
        const turn = this.requireTurn(message.turnId);
        const endMs = time(message.audioProcessedMs);
        if (endMs < turn.startMs || (turn.endMs !== undefined && turn.endMs !== endMs))
          throw new Error('invalid_turn_end');
        turn.endMs = endMs;
        break;
      }
      case 'speechComplete': {
        const turn = this.requireTurn(message.turnId);
        const completeMs = time(message.audioProcessedMs);
        const content = text(message.transcript);
        if (completeMs < (turn.endMs ?? turn.startMs)) throw new Error('invalid_turn_completion');
        if (turn.text !== undefined && turn.text !== content) throw new Error('conflicting_final');
        if (turn.text === undefined) {
          this.retainedTextBytes += Buffer.byteLength(content);
          if (this.retainedTextBytes > MAX_RETAINED_TEXT_BYTES)
            throw new Error('transcript_history_limit');
        }
        turn.endMs ??= completeMs;
        turn.text = content;
        // A later turn may finish first. Preserve the original speech order.
        while (this.pending[0]?.text !== undefined) {
          const ready = this.pending.shift() as Turn;
          ready.emitted = true;
          ready.speaker = this.speakerFor(ready);
          if (ready.text?.trim())
            frames.push({
              t: 'final',
              sourceTurnId: `meta:${ready.id}`,
              text: ready.text,
              startMs: ready.startMs,
              endMs: ready.endMs as number,
              ...(ready.speaker ? { speaker: ready.speaker } : {}),
              boundaryReason: 'endpoint',
              ...(this.diarization ? { speakerSegments: this.segmentsFor(ready) } : {}),
            });
        }
        break;
      }
      case 'speaker': {
        if (!this.diarization) break;
        const endMs = time(message.audioProcessedMs);
        if (this.speakerCursor === undefined || endMs < this.speakerCursor)
          throw new Error('invalid_speaker_span');
        const span = { startMs: this.speakerCursor, endMs, label: label(message.label) };
        this.speakerCursor = endMs;
        for (const turn of this.turns.values()) {
          if (
            span.endMs <= turn.startMs ||
            span.startMs >= (turn.endMs ?? Number.POSITIVE_INFINITY)
          )
            continue;
          if (turn.spans.length >= 512) throw new Error('speaker_span_limit');
          if (++this.retainedSpans > MAX_RETAINED_SPANS) throw new Error('speaker_history_limit');
          turn.spans.push(span);
          if (turn.emitted && turn.text?.trim()) {
            const speaker = this.speakerFor(turn);
            turn.speaker = speaker;
            frames.push({
              t: 'speaker_revision',
              sourceTurnId: `meta:${turn.id}`,
              segments: this.segmentsFor(turn),
            });
          }
        }
        break;
      }
      // Unknown event types are explicitly forward-compatible in Meta's schema.
      case 'error':
        throw new Error('provider_error');
    }
    return frames;
  }

  complete(): void {
    if (this.pending.length) throw new Error('incomplete_turns');
  }

  private requireTurn(id: unknown): Turn {
    const turn = this.turns.get(turnId(id));
    if (!turn) throw new Error('unknown_turn');
    return turn;
  }

  private speakerFor(turn: Turn): string | undefined {
    if (!this.diarization || turn.endMs === undefined) return undefined;
    let covered = turn.startMs;
    let owner: string | undefined;
    for (const span of turn.spans) {
      if (span.startMs > covered || !span.label || (owner && owner !== span.label))
        return undefined;
      owner = span.label;
      covered = Math.max(covered, Math.min(span.endMs, turn.endMs));
    }
    return covered >= turn.endMs ? owner : undefined;
  }

  private segmentsFor(turn: Turn): Array<{ startMs: number; endMs: number; speaker?: string }> {
    const endMs = turn.endMs ?? turn.startMs;
    const segments: Array<{ startMs: number; endMs: number; speaker?: string }> = [];
    let cursor = turn.startMs;
    for (const span of turn.spans) {
      const start = Math.max(cursor, span.startMs);
      const end = Math.min(endMs, span.endMs);
      if (end <= start) continue;
      if (start > cursor) segments.push({ startMs: cursor, endMs: start });
      const previous = segments.at(-1);
      if (previous && previous.endMs === start && previous.speaker === span.label)
        previous.endMs = end;
      else
        segments.push({
          startMs: start,
          endMs: end,
          ...(span.label ? { speaker: span.label } : {}),
        });
      cursor = end;
    }
    if (cursor < endMs) segments.push({ startMs: cursor, endMs });
    return segments;
  }
}

export type MetaUpstreamOptions = {
  diarization?: boolean;
  language?: string;
  /** Dependency injection for protocol tests; production always uses the pinned endpoint. */
  connect?: (url: string) => WebSocket;
};

/** Server-only credentials, bounded lossless buffering, and an explicit final drain. */
export function openMetaUpstream(
  apiKey: string,
  hooks: RelayUpstreamHooks,
  options: MetaUpstreamOptions = {}
): RelayUpstream {
  if (options.language !== undefined && !isMetaStreamingLanguage(options.language)) {
    throw new Error('unsupported_meta_language');
  }
  const parser = new MetaTurnParser(options.diarization ?? false);
  const socket =
    options.connect?.(META_URL) ??
    new WebSocket(META_URL, {
      handshakeTimeout: 10_000,
      maxPayload: 1024 * 1024,
    });
  const queue: Buffer[] = [];
  let queuedBytes = 0;
  let ready = false;
  let ending = false;
  let endSent = false;
  let terminal = false;
  let nextSend = 0;
  let sending = false;
  let providerFailed = false;
  let errorTimer: ReturnType<typeof setTimeout> | undefined;
  let sendTimer: ReturnType<typeof setTimeout> | undefined;
  let drainTimer: ReturnType<typeof setTimeout> | undefined;
  const handshakeTimer = setTimeout(() => fail('handshake_timeout'), 10_000);
  const timer = setInterval(pump, 10);

  function cleanup() {
    clearTimeout(handshakeTimer);
    clearTimeout(drainTimer);
    clearTimeout(errorTimer);
    clearTimeout(sendTimer);
    clearInterval(timer);
    queue.length = 0;
    queuedBytes = 0;
  }
  function fail(code: string) {
    if (terminal) return;
    terminal = true;
    cleanup();
    hooks.onFrame({
      t: 'error',
      code: `meta:${code}`,
      message: `Muse transcription failed (${code}).`,
    });
    socket.terminate();
    hooks.onClose();
  }
  function pump() {
    if (
      terminal ||
      providerFailed ||
      !ready ||
      sending ||
      endSent ||
      socket.readyState !== WebSocket.OPEN
    )
      return;
    if (socket.bufferedAmount > MAX_QUEUE_BYTES) {
      fail('upstream_backpressure');
      return;
    }
    if (Date.now() < nextSend) return;
    if (queuedBytes < FRAME_BYTES && !ending) {
      // Do not bank idle time as permission to burst future audio.
      nextSend = Math.max(nextSend, Date.now());
      return;
    }
    if (queuedBytes > 0) {
      const size = Math.min(FRAME_BYTES, queuedBytes);
      const chunk = Buffer.allocUnsafe(size);
      let offset = 0;
      while (offset < size) {
        const first = queue[0];
        if (!first) {
          fail('audio_queue_inconsistent');
          return;
        }
        const count = Math.min(first.length, size - offset);
        first.copy(chunk, offset, 0, count);
        if (count === first.length) queue.shift();
        else queue[0] = first.subarray(count);
        offset += count;
      }
      queuedBytes -= size;
      sending = true;
      // Carry small timer delays forward on the sample clock. Limit recovery
      // credit to one packet so an event-loop stall cannot create a burst.
      nextSend = Math.max(nextSend, Date.now() - 80) + size / BYTES_PER_MS;
      sendTimer = setTimeout(() => fail('audio_send_timeout'), 5_000);
      socket.send(chunk, { binary: true }, (error) => {
        clearTimeout(sendTimer);
        sending = false;
        if (error) fail('audio_send_failed');
      });
    } else if (ending) {
      endSent = true;
      socket.send(JSON.stringify({ type: 'endStream' }), (error) => {
        if (error) fail('end_send_failed');
      });
    }
  }
  socket.on('open', () => {
    if (terminal) return;
    socket.send(
      JSON.stringify({
        authorization: { accessToken: `Bearer ${apiKey}` },
        audioEncoding: 'PCM_16KHZ',
        model: 'muse-voice-transcribe-1.0',
        mode: options.diarization ? 'DIARIZATION' : 'ENDPOINTING',
        partialMode: 'CUMULATIVE',
        ...(options.language ? { languageBias: [LANGUAGE_NAMES[options.language]] } : {}),
      }),
      (error) => {
        if (error) fail('handshake_send_failed');
      }
    );
  });
  socket.on('message', (raw, binary) => {
    if (terminal) return;
    const bytes = Array.isArray(raw) ? Buffer.concat(raw) : Buffer.from(raw as ArrayBuffer);
    if (binary || bytes.length > 1024 * 1024) {
      fail('invalid_frame');
      return;
    }
    try {
      const message: unknown = JSON.parse(bytes.toString());
      if (!message || typeof message !== 'object' || Array.isArray(message))
        throw new Error('invalid_frame');
      const event = message as Record<string, unknown>;
      if (event.type === 'error') {
        // The next close code distinguishes request, quota and backend errors.
        // Never forward the free-form provider message or its session id.
        if (!providerFailed) {
          providerFailed = true;
          errorTimer = setTimeout(() => fail('provider_error'), 1_000);
        }
        return;
      }
      if (providerFailed) return;
      if (!ready) {
        if (event.type !== undefined || typeof event.sessionId !== 'string' || !event.sessionId)
          throw new Error('handshake_rejected');
        ready = true;
        nextSend = Date.now();
        clearTimeout(handshakeTimer);
        hooks.onReady();
      } else {
        for (const frame of parser.accept(event)) hooks.onFrame(frame);
      }
    } catch (error) {
      const code =
        error instanceof Error && /^[a-z_]+$/.test(error.message) ? error.message : 'invalid_frame';
      fail(code);
    }
  });
  socket.on('close', (code) => {
    if (terminal) return;
    if (code !== 1000 || !endSent || providerFailed) {
      fail(
        code === 1008
          ? 'request_rejected'
          : code === 1013
            ? 'rate_limited'
            : code === 1011
              ? 'backend_error'
              : providerFailed
                ? 'provider_error'
                : 'unexpected_close'
      );
      return;
    }
    try {
      parser.complete();
    } catch {
      fail('incomplete_turns');
      return;
    }
    terminal = true;
    cleanup();
    hooks.onFrame({ t: 'complete' });
    hooks.onClose();
  });
  socket.on('error', () => fail('upstream_socket_error'));
  return {
    pushPcm(frame) {
      if (terminal) return;
      if (ending || frame.length % 2 !== 0) {
        fail('invalid_audio');
        return;
      }
      if (queuedBytes + frame.length + socket.bufferedAmount > MAX_QUEUE_BYTES) {
        fail('audio_backlog_limit');
        return;
      }
      if (frame.length) {
        queue.push(Buffer.from(frame));
        queuedBytes += frame.length;
      }
    },
    close() {
      if (terminal || ending) return;
      ending = true;
      drainTimer = setTimeout(() => fail('completion_timeout'), 12_000);
      pump();
    },
    abort() {
      if (terminal) return;
      terminal = true;
      cleanup();
      socket.terminate();
    },
  };
}
