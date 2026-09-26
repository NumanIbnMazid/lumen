import { type ClientOptions, type RawData, WebSocket } from 'ws';
import type { RelayDownFrame, RelayUpstream, RelayUpstreamHooks } from './live-relay.js';

const MODEL = 'universal-3-5-pro';
const PCM_BYTES_PER_MS = 32;
const PACKET_BYTES = 1_600;
const MAX_QUEUE_BYTES = 160_000;
const MAX_MESSAGE_BYTES = 1024 * 1024;
const MAX_WORDS = 512;
const MAX_SESSION_WORDS = 200_000;
const MAX_SESSION_TEXT_BYTES = 8 * 1024 * 1024;
const MAX_TURNS = 20_000;
const BEGIN_TIMEOUT_MS = 10_000;
const DRAIN_TIMEOUT_MS = 15_000;
const SEND_TIMEOUT_MS = 5_000;
const LANGUAGES = new Set([
  'en',
  'es',
  'fr',
  'de',
  'it',
  'pt',
  'tr',
  'nl',
  'sv',
  'no',
  'da',
  'fi',
  'hi',
  'vi',
  'ar',
  'he',
  'ja',
  'zh',
]);

export function isAssemblyAiStreamingLanguage(language: string): boolean {
  return LANGUAGES.has(language);
}

export interface AssemblyAiUpstreamOptions {
  diarizationEnabled?: boolean;
  languageHints?: string[];
  /** Injection seam for protocol tests; production always uses the pinned endpoint. */
  webSocketFactory?: (url: string, options: ClientOptions) => WebSocket;
}

interface Word {
  text: string;
  startMs: number;
  endMs: number;
  speaker?: string;
  score?: number;
}

interface Turn {
  text: string;
  words: Word[];
}

function record(value: unknown): Record<string, unknown> | undefined {
  return value !== null && typeof value === 'object' && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : undefined;
}

function timestamp(value: unknown): value is number {
  return Number.isSafeInteger(value) && (value as number) >= 0;
}

function speaker(value: unknown): string | undefined {
  return typeof value === 'string' && /^[A-Z]{1,2}$/.test(value) ? value : undefined;
}

function parseWords(value: unknown, diarization: boolean): Word[] | undefined {
  if (!Array.isArray(value) || value.length > MAX_WORDS) return undefined;
  const words: Word[] = [];
  for (const item of value) {
    const word = record(item);
    if (
      !word ||
      typeof word.text !== 'string' ||
      !word.text.trim() ||
      [...word.text].length > 128 ||
      !timestamp(word.start) ||
      !timestamp(word.end) ||
      word.end < word.start ||
      word.start < (words.at(-1)?.startMs ?? 0)
    ) {
      return undefined;
    }
    const score =
      typeof word.confidence === 'number' &&
      Number.isFinite(word.confidence) &&
      word.confidence >= 0 &&
      word.confidence <= 1
        ? word.confidence
        : undefined;
    const label = diarization ? speaker(word.speaker) : undefined;
    words.push({
      text: word.text,
      startMs: word.start,
      endMs: word.end,
      ...(label ? { speaker: label } : {}),
      ...(score === undefined ? {} : { score }),
    });
  }
  return words;
}

function sameContent(previous: Turn, text: string, words: Word[]): boolean {
  return (
    previous.text === text &&
    previous.words.length === words.length &&
    previous.words.every((word, index) => {
      const candidate = words[index];
      return (
        candidate &&
        word.text === candidate.text &&
        word.startMs === candidate.startMs &&
        word.endMs === candidate.endMs
      );
    })
  );
}

/** Locate words without rewriting the provider's formatted text or guessing gaps. */
function formattedWordStarts(text: string, words: Word[]): number[] | null {
  const separators = /^[\p{P}\p{Z}\s]*$/u;
  const starts: number[] = [];
  let cursor = 0;
  for (const word of words) {
    const start = text.indexOf(word.text, cursor);
    if (start < 0 || !separators.test(text.slice(cursor, start))) return null;
    const nextMatch = text.indexOf(word.text, start + 1);
    if (nextMatch >= 0 && separators.test(text.slice(cursor, nextMatch))) return null;
    starts.push(start);
    cursor = start + word.text.length;
  }
  return separators.test(text.slice(cursor)) ? starts : null;
}

/** AssemblyAI v3, mono PCM16/16kHz. No permanent credential leaves this socket. */
export function openAssemblyAiUpstream(
  apiKey: string,
  hooks: RelayUpstreamHooks,
  options: AssemblyAiUpstreamOptions = {}
): RelayUpstream {
  const diarization = options.diarizationEnabled ?? true;
  const languages = options.languageHints ?? [];
  if (!apiKey.trim()) throw new Error('AssemblyAI API key is not configured');
  if (languages.some((language) => !isAssemblyAiStreamingLanguage(language))) {
    throw new Error('AssemblyAI does not support the requested streaming language');
  }
  const url = new URL('wss://streaming.assemblyai.com/v3/ws');
  url.search = new URLSearchParams({
    speech_model: MODEL,
    sample_rate: '16000',
    encoding: 'pcm_s16le',
    speaker_labels: String(diarization),
    continuous_partials: 'true',
    include_partial_turns: 'true',
    language_detection: 'true',
    mode: 'balanced',
    ...(languages.length ? { language_codes: JSON.stringify([...new Set(languages)]) } : {}),
  }).toString();
  const socket = (
    options.webSocketFactory ?? ((address, settings) => new WebSocket(address, settings))
  )(url.toString(), {
    headers: { Authorization: apiKey },
    handshakeTimeout: 8_000,
    maxPayload: MAX_MESSAGE_BYTES,
  });
  let ready = false;
  let stopped = false;
  let ending = false;
  let terminateSent = false;
  let sending = false;
  let nextSendAt: number | undefined;
  let blockedSince: number | undefined;
  let queue = Buffer.alloc(0);
  let receivedBytes = 0;
  let sentBytes = 0;
  let finalEndMs = 0;
  let totalEndMs = 0;
  let latestTurn = -1;
  let pendingText = false;
  let pendingRevision: { order: number; words: Word[] } | undefined;
  let retainedWords = 0;
  let retainedTextBytes = 0;
  const turns = new Map<number, Turn>();
  let pumpTimer: ReturnType<typeof setTimeout> | undefined;
  let sendTimer: ReturnType<typeof setTimeout> | undefined;
  let drainTimer: ReturnType<typeof setTimeout> | undefined;
  const beginTimer = setTimeout(() => fail('begin_timeout'), BEGIN_TIMEOUT_MS);

  function cleanup(): void {
    clearTimeout(beginTimer);
    clearTimeout(pumpTimer);
    clearTimeout(sendTimer);
    clearTimeout(drainTimer);
    queue = Buffer.alloc(0);
    turns.clear();
    pendingRevision = undefined;
  }

  function finish(abort: boolean): void {
    if (stopped) return;
    stopped = true;
    cleanup();
    if (abort) socket.terminate();
    else socket.close(1000);
    hooks.onClose();
  }

  function fail(code: string): void {
    if (stopped) return;
    // Never expose vendor messages, close reasons, or network exceptions: these
    // can contain credentials, request URLs, or transcript text.
    hooks.onFrame({
      t: 'error',
      code: `assemblyai:${code}`,
      message: 'AssemblyAI streaming session failed',
    });
    finish(true);
  }

  function schedule(delay = 0): void {
    if (stopped || pumpTimer) return;
    pumpTimer = setTimeout(() => {
      pumpTimer = undefined;
      pump();
    }, delay);
  }

  function send(data: Buffer | string, bytes = 0): void {
    sending = true;
    sendTimer = setTimeout(() => fail('send_timeout'), SEND_TIMEOUT_MS);
    try {
      socket.send(data, { binary: Buffer.isBuffer(data) }, (error) => {
        if (stopped) return;
        clearTimeout(sendTimer);
        sending = false;
        if (error) return fail('send_failed');
        sentBytes += bytes;
        schedule();
      });
    } catch {
      fail('send_failed');
    }
  }

  function pump() {
    if (stopped || !ready || sending || terminateSent) return;
    if (socket.readyState !== WebSocket.OPEN) return fail('socket_unavailable');
    if (socket.bufferedAmount > PACKET_BYTES) {
      blockedSince ??= Date.now();
      if (Date.now() - blockedSince >= SEND_TIMEOUT_MS) return fail('send_timeout');
      schedule(20);
      return;
    }
    blockedSince = undefined;
    if (queue.length >= PACKET_BYTES || (ending && queue.length > 0)) {
      const now = Date.now();
      // Anchor pacing to accumulated sample duration so timer lateness cannot
      // become permanent audio lag. Recover at most one packet after a stall.
      nextSendAt = Math.max(nextSendAt ?? now, now - PACKET_BYTES / PCM_BYTES_PER_MS);
      const delay = nextSendAt - now;
      if (delay > 0) return schedule(delay);
      const size = Math.min(PACKET_BYTES, queue.length);
      const packet = queue.subarray(0, size);
      queue = queue.subarray(size);
      nextSendAt += size / PCM_BYTES_PER_MS;
      send(packet, size);
    } else if (ending) {
      terminateSent = true;
      send(JSON.stringify({ type: 'Terminate' }));
    } else {
      // An input underrun starts a fresh pacing interval; idle time is not
      // credit for bursting the next arriving audio frame.
      nextSendAt = undefined;
    }
  }

  function revision(turnOrder: number, words: Word[]) {
    const previous = turns.get(turnOrder);
    if (!previous) return fail('unknown_revision');
    if (previous.words.every((word, index) => word.speaker === words[index]?.speaker)) return;
    previous.words = words;
    hooks.onFrame({
      t: 'speaker_revision',
      sourceTurnId: `assemblyai:${turnOrder}`,
      segments: words.map(({ startMs, endMs, speaker: label }) => ({
        startMs,
        endMs,
        ...(label ? { speaker: label } : {}),
      })),
    });
  }

  function onTurn(message: Record<string, unknown>) {
    if (
      !timestamp(message.turn_order) ||
      typeof message.transcript !== 'string' ||
      message.transcript.length > 65_536 ||
      typeof message.end_of_turn !== 'boolean' ||
      typeof message.turn_is_formatted !== 'boolean'
    )
      return fail('invalid_turn');
    const order = message.turn_order;
    const text = message.transcript;
    const words = parseWords(message.words, diarization);
    if (!words) return fail('invalid_words');
    const isFinal = message.end_of_turn && message.turn_is_formatted;
    const previous = turns.get(order);
    if (previous) {
      if (!isFinal || !sameContent(previous, text, words)) return fail('conflicting_final');
      return revision(order, words);
    }
    if (order < latestTurn || (order > latestTurn && pendingText)) return fail('unfinished_turn');
    latestTurn = order;
    const startMs = words[0]?.startMs;
    const endMs = words.length ? Math.max(...words.map((word) => word.endMs)) : undefined;
    totalEndMs = Math.max(totalEndMs, endMs ?? 0);
    const sourceTurnId = `assemblyai:${order}`;
    const language =
      typeof message.language_code === 'string' && LANGUAGES.has(message.language_code)
        ? message.language_code
        : undefined;
    if (!isFinal) {
      pendingText = text.trim().length > 0;
      const label = diarization ? speaker(message.speaker_label) : undefined;
      hooks.onFrame({
        t: 'partial',
        sourceTurnId,
        text,
        ...(startMs === undefined ? {} : { startMs }),
        ...(endMs === undefined ? {} : { endMs }),
        ...(language ? { language } : {}),
        ...(label ? { speaker: label } : {}),
      });
      return;
    }
    if (text.trim() && !words.length) return fail('missing_final_timing');
    if (!text.trim() && words.length) return fail('invalid_turn');
    if (
      pendingRevision?.order === order &&
      !sameContent({ text, words }, text, pendingRevision.words)
    ) {
      return fail('invalid_revision');
    }
    const textBytes =
      Buffer.byteLength(text) + words.reduce((sum, word) => sum + Buffer.byteLength(word.text), 0);
    if (
      turns.size >= MAX_TURNS ||
      retainedWords + words.length > MAX_SESSION_WORDS ||
      retainedTextBytes + textBytes > MAX_SESSION_TEXT_BYTES
    ) {
      return fail('session_capacity');
    }
    pendingText = false;
    retainedWords += words.length;
    retainedTextBytes += textBytes;
    turns.set(order, { text, words });
    finalEndMs = Math.max(finalEndMs, endMs ?? 0);
    const groups: [Word, ...Word[]][] = [];
    for (const word of words) {
      const last = groups[groups.length - 1];
      if (!last || last[0].speaker !== word.speaker) groups.push([word]);
      else last.push(word);
    }
    const wordStarts = groups.length > 1 ? formattedWordStarts(text, words) : null;
    const segments: Array<{ text: string; words: [Word, ...Word[]]; speaker: string | undefined }> =
      [];
    if (groups.length > 1 && !wordStarts) {
      // Preserve all text and timing, but withhold a mixed turn's ownership
      // when its lexical words cannot locate a unique formatted-text split.
      const first = words[0];
      if (first) segments.push({ text, words: [first, ...words.slice(1)], speaker: undefined });
    } else {
      let wordOffset = 0;
      for (const group of groups) {
        const start = wordOffset === 0 ? 0 : wordStarts?.[wordOffset];
        wordOffset += group.length;
        const end = wordStarts?.[wordOffset] ?? text.length;
        segments.push({ text: text.slice(start, end), words: group, speaker: group[0].speaker });
      }
    }
    for (const [index, segment] of segments.entries()) {
      const group = segment.words;
      const scores = group.flatMap((word) => (word.score === undefined ? [] : [word.score]));
      const frame: RelayDownFrame = {
        t: 'final',
        sourceTurnId,
        text: segment.text,
        startMs: group[0].startMs,
        endMs: Math.max(...group.map((word) => word.endMs)),
        ...(segment.speaker ? { speaker: segment.speaker } : {}),
        ...(language ? { language } : {}),
        boundaryReason: index === segments.length - 1 ? 'endpoint' : 'speaker_change',
        lexicalEvidence: group.map(({ speaker: _speaker, ...evidence }) => evidence),
        ...(scores.length
          ? {
              confidence: scores.reduce((sum, value) => sum + value, 0) / scores.length,
            }
          : {}),
      };
      hooks.onFrame(frame);
    }
    if (pendingRevision?.order === order) {
      revision(order, pendingRevision.words);
      pendingRevision = undefined;
    }
  }

  socket.on('message', (data: RawData, isBinary: boolean) => {
    if (stopped) return;
    const bytes = Array.isArray(data) ? Buffer.concat(data) : Buffer.from(data as ArrayBuffer);
    if (isBinary || bytes.length > MAX_MESSAGE_BYTES) return fail('invalid_message');
    let message: Record<string, unknown> | undefined;
    try {
      message = record(JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes)));
    } catch {
      return fail('invalid_message');
    }
    if (!message || typeof message.type !== 'string') return fail('invalid_message');
    if (message.type === 'Begin') {
      const config = record(message.configuration);
      if (ready || !config || config.model !== MODEL || config.speaker_labels !== diarization) {
        return fail('configuration_mismatch');
      }
      ready = true;
      clearTimeout(beginTimer);
      hooks.onReady();
      schedule();
      return;
    }
    if (!ready) return fail('message_before_begin');
    switch (message.type) {
      case 'Turn':
        onTurn(message);
        break;
      case 'SpeakerRevision': {
        if (
          !terminateSent ||
          !diarization ||
          !Array.isArray(message.revisions) ||
          message.revisions.length > MAX_TURNS
        )
          return fail('invalid_revision');
        for (const item of message.revisions) {
          const value = record(item);
          if (!value || !timestamp(value.turn_order)) return fail('invalid_revision');
          const previous = turns.get(value.turn_order);
          const words = parseWords(value.words, true);
          if (!words) return fail('invalid_revision');
          if (!previous && value.turn_order === latestTurn && pendingText && !pendingRevision) {
            // Termination can flush speaker refinement before the current
            // turn's final. Compare against final timing, never partial timing.
            pendingRevision = { order: value.turn_order, words };
            continue;
          }
          if (!previous || !sameContent(previous, previous.text, words)) {
            return fail('invalid_revision');
          }
          revision(value.turn_order, words);
        }
        break;
      }
      case 'Termination':
        if (!terminateSent || queue.length || sending || pendingText || pendingRevision)
          return fail('premature_termination');
        hooks.onFrame({
          t: 'complete',
          progress: {
            relayAudioReceivedMs: receivedBytes / PCM_BYTES_PER_MS,
            upstreamAudioSentMs: sentBytes / PCM_BYTES_PER_MS,
            upstreamQueueMs: 0,
            droppedAudioMs: 0,
            finalAudioProcMs: finalEndMs,
            totalAudioProcMs: totalEndMs,
            relayEmittedAtMs: Date.now(),
          },
        });
        finish(false);
        break;
      case 'SpeechStarted':
      case 'Heartbeat':
        break;
      default:
        fail('upstream_error');
    }
  });
  socket.on('error', () => fail('transport_error'));
  socket.on('close', () => {
    if (!stopped) fail('unexpected_close');
  });

  return {
    pushPcm(frame) {
      if (stopped) return;
      if (ending) return fail('audio_after_stop');
      if (frame.length % 2) return fail('invalid_pcm');
      if (frame.length + queue.length > MAX_QUEUE_BYTES) return fail('audio_backpressure');
      receivedBytes += frame.length;
      queue = Buffer.concat([queue, frame]);
      schedule();
    },
    close() {
      if (stopped || ending) return;
      ending = true;
      drainTimer = setTimeout(() => fail('drain_timeout'), DRAIN_TIMEOUT_MS);
      schedule();
    },
    abort() {
      finish(true);
    },
  };
}
