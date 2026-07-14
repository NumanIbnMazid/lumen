import type { KeyObject } from 'node:crypto';
import type { IncomingMessage, Server } from 'node:http';
import type { Duplex } from 'node:stream';
import { WebSocket, WebSocketServer } from 'ws';
import { type RelayTicketClaims, verifyRelayTicket } from '../providers/live-provisioning.js';

/**
 * Lumen audio relay (LUM-0062) for `server-proxy` vendors (Soniox). The desktop
 * connects here with a single-use relay ticket — NOT a vendor key. The server
 * holds the vendor key, opens the upstream vendor socket, forwards the desktop's
 * PCM, and streams back NORMALIZED transcript frames. Vendor-specific framing +
 * segmentation live in the upstream adapter, so the desktop relay client is
 * vendor-agnostic and the vendor key never leaves this process.
 *
 *   desktop ──(relay ticket)──▶ /live-relay ──(server key)──▶ vendor WSS
 *           ◀── {t:'partial'|'final'|'error', ...} ── normalized ──◀
 */

const RELAY_PATH = '/live-relay';

/** Normalized frame sent down to the desktop relay client. */
export type RelayDownFrame =
  | {
      t: 'partial';
      text: string;
      speaker?: string;
      language?: string;
      startMs?: number;
      endMs?: number;
    }
  | {
      t: 'final';
      text: string;
      speaker?: string;
      language?: string;
      startMs: number;
      endMs: number;
      progress?: SonioxRelayProgress;
    }
  | { t: 'error'; message: string };

/** A vendor upstream: holds the key, ingests PCM, emits normalized frames. */
export interface RelayUpstream {
  pushPcm(frame: Buffer): void;
  close(): void;
}

export interface RelayUpstreamHooks {
  onFrame(frame: RelayDownFrame): void;
  onClose(): void;
}

export interface SonioxRelayProgress {
  /** Audio accepted from the desktop relay, derived from 16 kHz mono PCM bytes. */
  relayAudioReceivedMs: number;
  /** Audio whose WebSocket send callback completed toward Soniox. */
  upstreamAudioSentMs: number;
  /** Application-owned audio waiting for the serialized upstream pump. */
  upstreamQueueMs: number;
  /** Audio deliberately skipped to preserve realtime under backpressure. */
  droppedAudioMs: number;
  /** Soniox audio clock processed into final tokens. */
  finalAudioProcMs: number;
  /** Soniox audio clock processed into final + provisional tokens. */
  totalAudioProcMs: number;
  /** Relay wall clock immediately before the normalized final is sent. */
  relayEmittedAtMs: number;
}

export interface LiveRelayDeps {
  sonioxApiKey: string | null;
  signingPublicKey: KeyObject;
}

/**
 * Single-use ticket enforcement. A ticket's `jti` is burned on first use; a
 * replay is refused. Entries self-expire (tickets are 30s-lived, so a short
 * sweep keeps the set bounded without unbounded growth under load).
 */
export class JtiGuard {
  private readonly seen = new Map<string, number>();
  tryUse(jti: string, expMs: number): boolean {
    this.sweep();
    if (this.seen.has(jti)) return false;
    this.seen.set(jti, expMs);
    return true;
  }
  private sweep(): void {
    const now = Date.now();
    for (const [jti, exp] of this.seen) {
      if (exp <= now) this.seen.delete(jti);
    }
  }
}

export function attachLiveRelay(server: Server, deps: LiveRelayDeps): void {
  const wss = new WebSocketServer({ noServer: true });
  const jtiGuard = new JtiGuard();

  server.on('upgrade', (req: IncomingMessage, socket: Duplex, head: Buffer) => {
    let url: URL;
    try {
      url = new URL(req.url ?? '', 'http://localhost');
    } catch {
      return;
    }
    if (url.pathname !== RELAY_PATH) return; // not ours — leave for other upgrade handlers

    const ticket = url.searchParams.get('ticket') ?? '';
    const claims = ticket ? verifyRelayTicket(ticket, deps.signingPublicKey) : null;
    if (!claims || !jtiGuard.tryUse(claims.jti, claims.exp)) {
      socket.write('HTTP/1.1 401 Unauthorized\r\n\r\n');
      socket.destroy();
      return;
    }
    wss.handleUpgrade(req, socket, head, (ws) => handleConnection(ws, claims, deps));
  });
}

function handleConnection(ws: WebSocket, claims: RelayTicketClaims, deps: LiveRelayDeps): void {
  const send = (f: RelayDownFrame) => {
    if (ws.readyState === WebSocket.OPEN) ws.send(JSON.stringify(f));
  };

  const upstream = openUpstream(claims.vendor, deps, {
    onFrame: send,
    onClose: () => ws.close(),
  });
  if (!upstream) {
    send({ t: 'error', message: `no relay upstream for vendor ${claims.vendor}` });
    ws.close();
    return;
  }

  ws.on('message', (data: Buffer, isBinary: boolean) => {
    // Desktop sends raw 16 kHz mono PCM as binary frames. Ignore any text.
    if (isBinary && data.length === 0) upstream.close();
    else if (isBinary) upstream.pushPcm(data);
  });
  ws.on('close', () => upstream.close());
  ws.on('error', () => upstream.close());
}

/** Registry seam: map a server-proxy vendor to its upstream adapter. */
function openUpstream(
  vendor: string,
  deps: LiveRelayDeps,
  hooks: RelayUpstreamHooks
): RelayUpstream | null {
  if (vendor === 'soniox') {
    if (!deps.sonioxApiKey) return null;
    return openSonioxUpstream(deps.sonioxApiKey, hooks);
  }
  return null;
}

/** Case/punctuation/whitespace-insensitive key for duplicate-final detection. */
function normalizeForDedup(s: string): string {
  return s.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, '');
}

const SONIOX_WS_URL = 'wss://stt-rt.soniox.com/transcribe-websocket';
const SONIOX_MODEL = 'stt-rt-v5';
const ENDPOINT_TOKEN = '<end>';
// Soniox can stream already-final tokens for a long utterance before emitting
// an endpoint sentinel. Relay clients need stable final frames during that run
// so live captions + speaker jobs stay near-live instead of waiting for VAD.
// 1.2s matches the desktop acoustic embedder's minimum useful turn duration.
const MAX_FINAL_RUN_MS_BEFORE_FLUSH = 1200;
const PCM_BYTES_PER_MS = (16_000 * 2) / 1000;
// Soniox's official raw-PCM replay/proxy examples use 120ms audio packets.
// The desktop emits 20ms frames, so coalescing six frames cuts upstream WS
// message pressure 6x without adding more than 100ms of packetization delay.
const SONIOX_AUDIO_CHUNK_MS = 120;
const SONIOX_AUDIO_CHUNK_BYTES = SONIOX_AUDIO_CHUNK_MS * PCM_BYTES_PER_MS;
// Prefer HOLDING audio here over deleting it. Overflow drops are the single
// worst outcome in this relay: Soniox timestamps by audio POSITION, so every
// dropped byte shifts the vendor clock behind the tap 1:1, permanently — no
// amount of later catch-up repays it. A dropped span is also never embedded,
// so it is permanently lost speaker evidence (a no-compromise feature).
//
// If the vendor stalls, that audio must live SOMEWHERE. The old design hid it
// in the TLS write buffer: invisible to every gauge, and drainable only at the
// vendor's own (stalled) rate. Holding it here instead is strictly better — it
// is measurable, and `sonioxPumpPolicy` drains it at up to 3x once the stall
// clears. Sized to absorb a ~60s stall at the 0.25x vendor rate seen in the
// owner's incident (~45s of audio) without deleting a single sample; drop-oldest
// past this remains only as a hard last-resort bound.
const MAX_UPSTREAM_QUEUE_BYTES = 60_000 * PCM_BYTES_PER_MS;
const MAX_CONNECTING_QUEUE_BYTES = MAX_UPSTREAM_QUEUE_BYTES;
// Audio sitting in Node's TLS write buffer is INVISIBLE to the queue gauge but
// is pure caption lag: the vendor has not seen it. The previous 30_000ms
// allowance therefore permitted 30 SECONDS of caption lag by construction, and
// was the dominant term in the owner-reported 42-48s plateau (LUM-0107).
//
// The earlier 1_000ms value failed for a different reason — it sat BELOW the
// ~1.08s a healthy TLS socket legitimately retains, so the pump refused every
// packet and the queue deleted audio. 3_000ms clears that idle level with
// headroom while capping hidden, unrepayable wire backlog at 3s.
const MAX_UPSTREAM_SOCKET_BUFFER_BYTES = 3_000 * PCM_BYTES_PER_MS;
const SOCKET_DRAIN_POLL_MS = 10;
const SONIOX_SEND_INTERVAL_MS = 100;
const MAX_PUMP_BURST_PACKETS = 3;

/**
 * Sustained drain rate is `SONIOX_AUDIO_CHUNK_MS / intervalMs` — each pump turn
 * sends one 120ms packet and advances the deadline by `intervalMs`. Burst count
 * only releases already-overdue packets; it does NOT raise sustained
 * throughput (the deadline-debt clamp bounds it). So the interval is the only
 * knob that makes a backlog repayable, and pinning it at 100ms capped recovery
 * at 1.2x — a 42s deficit repays at 0.2x/s, i.e. 210s, longer than the meeting.
 * That is why the owner's lag plateaued instead of recovering (LUM-0107).
 *
 * Scale the interval with the backlog so a deficit drains in seconds:
 *   idle      -> 100ms => 1.2x (near-realtime cadence, unchanged)
 *   >=500ms   ->  60ms => 2.0x
 *   >=1_200ms ->  40ms => 3.0x
 * Soniox warns against LARGE bursts, not against a bounded catch-up: the vendor
 * demonstrably absorbed 1.23x (its old ceiling) during the owner's recovery, so
 * it was never the limiter. Burst count stays bounded so a cold handshake can
 * still never dump seconds of audio in one turn.
 */
export function sonioxPumpPolicy(queueBytes: number): {
  intervalMs: number;
  maxBurstPackets: number;
} {
  const queueMs = Math.max(0, queueBytes) / PCM_BYTES_PER_MS;
  if (queueMs >= 1_200) {
    return { intervalMs: 40, maxBurstPackets: 6 };
  }
  if (queueMs >= 500) {
    return { intervalMs: 60, maxBurstPackets: 4 };
  }
  return { intervalMs: SONIOX_SEND_INTERVAL_MS, maxBurstPackets: MAX_PUMP_BURST_PACKETS };
}

/**
 * Sustained upstream drain rate (x realtime) for a given backlog — the property
 * that actually determines whether caption lag recovers. Exported so the
 * regression test asserts the RATE, not just the interval constant.
 */
export function sonioxDrainRate(queueBytes: number): number {
  return SONIOX_AUDIO_CHUNK_MS / sonioxPumpPolicy(queueBytes).intervalMs;
}

/** Max audio (ms) that can hide unflushed in the upstream socket = structural caption-lag floor. */
export function maxHiddenWireAudioMs(): number {
  return MAX_UPSTREAM_SOCKET_BUFFER_BYTES / PCM_BYTES_PER_MS;
}

export type RelayHealthStatus = 'ok' | 'dropping-audio' | 'socket-backlog' | 'vendor-behind';

export interface RelayHealth {
  status: RelayHealthStatus;
  /**
   * What the USER actually feels: audio we have received but Soniox has not yet
   * processed. `upstreamAudioSentMs` cannot serve here — it counts bytes NODE
   * wrote to the socket, not bytes Soniox consumed, so it reads healthy while
   * audio is stranded in the TLS buffer. Only `totalAudioProcMs` (the vendor's
   * own clock) is ground truth. Nothing computed this before LUM-0107; it is
   * the number that would have read 42s in the owner's incident.
   */
  captionLagMs: number;
  /** Handed to the socket but not yet processed by the vendor (TLS buffer + vendor-side queue). */
  vendorBacklogMs: number;
  detail: string;
}

/** Caption lag a user would call broken. Below this, normal finalization jitter. */
const UNHEALTHY_CAPTION_LAG_MS = 5_000;
/** Wire backlog that means audio is stranded in the TLS buffer rather than merely in flight. */
const STRANDED_WIRE_MS = 2_000;

/**
 * Name which of the three failure modes the relay is in, so a single live run is
 * decisive instead of ambiguous. Pure so it is testable without a socket.
 *
 * Ordered by severity — `dropping-audio` first because it is the only one that is
 * IRREVERSIBLE: Soniox timestamps by audio position, so a dropped span shifts its
 * clock 1:1 forever (caption lag "heals" while the transcript silently keeps
 * holes) and that audio is never embedded ⇒ lost speaker evidence.
 */
export function classifyRelayHealth(
  progress: SonioxRelayProgress,
  wireBufferedMs: number
): RelayHealth {
  const captionLagMs = Math.max(0, progress.relayAudioReceivedMs - progress.totalAudioProcMs);
  const vendorBacklogMs = Math.max(0, progress.upstreamAudioSentMs - progress.totalAudioProcMs);
  const base = { captionLagMs, vendorBacklogMs };

  if (progress.droppedAudioMs > 0) {
    return {
      ...base,
      status: 'dropping-audio',
      detail: `${Math.round(progress.droppedAudioMs)}ms of audio was DELETED — the transcript has holes and that speaker evidence is gone for good. The upstream cannot keep up even with the 60s queue.`,
    };
  }
  if (captionLagMs >= UNHEALTHY_CAPTION_LAG_MS && wireBufferedMs >= STRANDED_WIRE_MS) {
    return {
      ...base,
      status: 'socket-backlog',
      detail: `${Math.round(wireBufferedMs)}ms of audio is stranded in the upstream TLS buffer — the socket is not flushing. Suspect the event loop is starved (is the desktop's ONNX on this same box?) or the network to Soniox.`,
    };
  }
  if (captionLagMs >= UNHEALTHY_CAPTION_LAG_MS) {
    return {
      ...base,
      status: 'vendor-behind',
      detail: `we handed Soniox ${Math.round(vendorBacklogMs)}ms it has not processed; the pump is draining but the vendor is not keeping up. Escalate to Soniox if this persists.`,
    };
  }
  return { ...base, status: 'ok', detail: 'live' };
}

/**
 * Application-owned bounded queue in front of the Soniox socket. `ws.send`
 * otherwise accepts frames into an internal buffer immediately, hiding an
 * arbitrarily old audio backlog from the relay. One 120ms packet is removed at
 * at a deadline-anchored pace with explicit socket backpressure.
 */
export class SonioxPcmQueue {
  private audio = Buffer.alloc(0);

  push(frame: Buffer, maxBytes = MAX_UPSTREAM_QUEUE_BYTES): number {
    this.audio = Buffer.concat([this.audio, frame]);
    const overflow = Math.max(0, this.audio.length - maxBytes);
    if (overflow > 0) this.audio = this.audio.subarray(overflow);
    return overflow;
  }

  take(allowPartial = false): Buffer | null {
    if (this.audio.length === 0) return null;
    if (!allowPartial && this.audio.length < SONIOX_AUDIO_CHUNK_BYTES) return null;
    const size = Math.min(SONIOX_AUDIO_CHUNK_BYTES, this.audio.length);
    const chunk = this.audio.subarray(0, size);
    this.audio = this.audio.subarray(size);
    return chunk;
  }

  get queuedBytes(): number {
    return this.audio.length;
  }
}

export class SonioxProgressTracker {
  private relayAudioReceivedMs = 0;
  private upstreamAudioSentMs = 0;
  private droppedAudioMs = 0;
  private finalAudioProcMs = 0;
  private totalAudioProcMs = 0;

  noteAudioReceived(bytes: number): void {
    this.relayAudioReceivedMs += Math.max(0, bytes) / PCM_BYTES_PER_MS;
  }

  noteAudioSent(bytes: number): void {
    this.upstreamAudioSentMs += Math.max(0, bytes) / PCM_BYTES_PER_MS;
  }

  noteAudioDropped(bytes: number): void {
    this.droppedAudioMs += Math.max(0, bytes) / PCM_BYTES_PER_MS;
  }

  noteProgress(finalAudioProcMs: number, totalAudioProcMs: number): void {
    this.finalAudioProcMs = Math.max(this.finalAudioProcMs, finalAudioProcMs);
    this.totalAudioProcMs = Math.max(this.totalAudioProcMs, totalAudioProcMs);
  }

  progress(nowMs: number, queuedBytes: number): SonioxRelayProgress {
    return {
      relayAudioReceivedMs: Math.round(this.relayAudioReceivedMs),
      upstreamAudioSentMs: Math.round(this.upstreamAudioSentMs),
      upstreamQueueMs: Math.round(queuedBytes / PCM_BYTES_PER_MS),
      droppedAudioMs: Math.round(this.droppedAudioMs),
      finalAudioProcMs: Math.round(this.finalAudioProcMs),
      totalAudioProcMs: Math.round(this.totalAudioProcMs),
      relayEmittedAtMs: nowMs,
    };
  }
}

export function shouldFlushFinalRun(
  startMs: number | null,
  endMs: number | null,
  sawFinalToken: boolean
): boolean {
  return (
    sawFinalToken &&
    startMs !== null &&
    endMs !== null &&
    Math.max(0, endMs - startMs) >= MAX_FINAL_RUN_MS_BEFORE_FLUSH
  );
}

export function sonioxPartialTiming(
  finalStartMs: number | null,
  finalEndMs: number | null,
  provisionalStartMs: number | null,
  provisionalEndMs: number | null
): { startMs: number; endMs: number } {
  const startMs = finalStartMs ?? provisionalStartMs ?? 0;
  return { startMs, endMs: provisionalEndMs ?? finalEndMs ?? startMs };
}

/**
 * Soniox upstream: holds the key, streams PCM, and does the vendor-specific
 * segmentation (accumulate final tokens; flush on `<end>`, speaker change, or a
 * long-enough already-final run) so the desktop receives clean partial/final frames.
 */
function openSonioxUpstream(apiKey: string, hooks: RelayUpstreamHooks): RelayUpstream {
  const up = new WebSocket(SONIOX_WS_URL, { handshakeTimeout: 8_000 });
  const audioQueue = new SonioxPcmQueue();
  let ready = false;
  let closed = false;
  let closing = false;
  let endSent = false;
  let pumpTimer: ReturnType<typeof setTimeout> | null = null;
  let nextPumpAtMs: number | null = null;
  let phase = 'connecting';
  let sawResponse = false;
  let sawToken = false;
  let loggedFirstAudioStats = false;
  let audioSumSquares = 0;
  let audioSampleCount = 0;
  let lastProgressLogAtMs = 0;
  let finalTokensReceived = 0;
  let provisionalTokensReceived = 0;
  let droppedBytesSinceLog = 0;
  let lastDropLogAtMs = 0;

  // in-flight segment
  let text = '';
  let startMs: number | null = null;
  let endMs: number | null = null;
  let speaker: string | undefined;
  let language: string | undefined;
  const progressTracker = new SonioxProgressTracker();
  // Last committed final — guards against a duplicate flush (two endpoint signals
  // for one utterance) emitting the same segment twice.
  let lastFinalText = '';
  let lastFinalStart = -1;

  const flush = () => {
    const trimmed = text.trim();
    if (trimmed.length === 0) {
      text = '';
      startMs = endMs = null;
      return;
    }
    const start = startMs ?? 0;
    const norm = normalizeForDedup(trimmed);
    // Same near-identical content at ~the same start = a duplicate flush (e.g. a
    // second endpoint signal, or an incremental vs endpoint-capitalized copy).
    // Compare case/punctuation-insensitively so "Feeling..." vs "feeling..." dedup.
    if (norm === lastFinalText && Math.abs(start - lastFinalStart) < 1500) {
      console.debug(`[relay:soniox] skipped duplicate final @${start}ms: ${trimmed.slice(0, 40)}`);
      text = '';
      startMs = endMs = null;
      return;
    }
    lastFinalText = norm;
    lastFinalStart = start;
    hooks.onFrame({
      t: 'final',
      text: trimmed,
      startMs: start,
      endMs: endMs ?? start,
      progress: progressTracker.progress(Date.now(), audioQueue.queuedBytes),
      ...(speaker ? { speaker } : {}),
      ...(language ? { language } : {}),
    });
    text = '';
    startMs = endMs = null;
  };

  const fail = (message: string) => {
    if (closed) return;
    hooks.onFrame({ t: 'error', message });
    closed = true;
    hooks.onClose();
  };

  const schedulePump = (delayMs: number) => {
    if (pumpTimer || closed) return;
    pumpTimer = setTimeout(() => {
      pumpTimer = null;
      pump();
    }, delayMs);
  };

  const pump = () => {
    if (!ready || closed || up.readyState !== WebSocket.OPEN) return;
    const nowMs = Date.now();
    nextPumpAtMs ??= nowMs;
    const pumpPolicy = sonioxPumpPolicy(audioQueue.queuedBytes);
    // Anchor cadence to the previous deadline, not "now + interval": event-loop
    // stalls may catch up only within the policy's bounded packet count, while
    // a cold handshake can never dump seconds of audio into the WebSocket in
    // one burst. 120ms audio
    // every 100ms gives bounded 1.2x recovery headroom without drifting below
    // realtime under dashboard/API load.
    nextPumpAtMs = Math.max(
      nextPumpAtMs,
      nowMs - (pumpPolicy.maxBurstPackets - 1) * pumpPolicy.intervalMs
    );
    let packetsSent = 0;
    while (
      Date.now() >= nextPumpAtMs &&
      packetsSent < pumpPolicy.maxBurstPackets &&
      up.bufferedAmount <= MAX_UPSTREAM_SOCKET_BUFFER_BYTES
    ) {
      const chunk = audioQueue.take(closing);
      if (!chunk) {
        if (closing && !endSent) {
          endSent = true;
          up.send('', (err) => {
            if (err) fail(`soniox end send: ${err.message}`);
          });
        }
        return;
      }
      if (!loggedFirstAudioStats) {
        loggedFirstAudioStats = true;
        let sumSquares = 0;
        for (let offset = 0; offset + 1 < chunk.length; offset += 2) {
          const normalized = chunk.readInt16LE(offset) / 32_768;
          sumSquares += normalized * normalized;
        }
        audioSumSquares += sumSquares;
        audioSampleCount += chunk.length / 2;
        const rms = Math.sqrt(sumSquares / Math.max(1, chunk.length / 2));
        const rmsDbfs = rms > 0 ? 20 * Math.log10(rms) : Number.NEGATIVE_INFINITY;
        console.info(`[relay:soniox] first audio RMS ${rmsDbfs.toFixed(1)} dBFS`);
      } else {
        for (let offset = 0; offset + 1 < chunk.length; offset += 2) {
          const normalized = chunk.readInt16LE(offset) / 32_768;
          audioSumSquares += normalized * normalized;
        }
        audioSampleCount += chunk.length / 2;
      }
      up.send(chunk, (err) => {
        if (err) {
          fail(`soniox audio send: ${err.message}`);
          return;
        }
        progressTracker.noteAudioSent(chunk.length);
      });
      if (progressTracker.progress(Date.now(), audioQueue.queuedBytes).upstreamAudioSentMs === 0) {
        console.info(`[relay:soniox] first ${chunk.length}-byte audio packet sent`);
      }
      packetsSent += 1;
      nextPumpAtMs += sonioxPumpPolicy(audioQueue.queuedBytes).intervalMs;
    }
    if (audioQueue.queuedBytes > 0 || up.bufferedAmount > MAX_UPSTREAM_SOCKET_BUFFER_BYTES) {
      const untilDeadline = Math.max(1, (nextPumpAtMs ?? Date.now()) - Date.now());
      schedulePump(Math.min(SOCKET_DRAIN_POLL_MS, untilDeadline));
    }
  };

  up.on('open', () => {
    phase = 'configuring';
    console.info('[relay:soniox] upstream connected; sending config');
    up.send(JSON.stringify(sonioxMeetingConfig(apiKey)), (err) => {
      if (err) {
        fail(`soniox config send: ${err.message}`);
        return;
      }
      ready = true;
      phase = 'streaming';
      console.info('[relay:soniox] config flushed; audio pump ready');
      pump();
    });
  });

  up.on('message', (raw: Buffer) => {
    let msg: {
      tokens?: Array<{
        text?: string;
        is_final?: boolean;
        speaker?: string | number;
        language?: string;
        start_ms?: number;
        end_ms?: number;
      }>;
      finished?: boolean;
      final_audio_proc_ms?: number;
      total_audio_proc_ms?: number;
      error_code?: number | null;
      error_message?: string | null;
      error_type?: string | null;
      message?: string | null;
    };
    try {
      msg = JSON.parse(raw.toString('utf8'));
    } catch {
      return;
    }
    if (!sawResponse) {
      sawResponse = true;
      console.info(`[relay:soniox] first response keys: ${Object.keys(msg).sort().join(',')}`);
    }
    if (msg.error_code != null || msg.error_type) {
      const detail = msg.error_message ?? msg.message ?? '';
      console.error(`[relay:soniox] ${msg.error_type ?? msg.error_code}: ${detail}`);
      hooks.onFrame({
        t: 'error',
        message: `soniox ${msg.error_type ?? msg.error_code}: ${detail}`,
      });
      up.close();
      return;
    }
    progressTracker.noteProgress(
      typeof msg.final_audio_proc_ms === 'number' ? msg.final_audio_proc_ms : 0,
      typeof msg.total_audio_proc_ms === 'number' ? msg.total_audio_proc_ms : 0
    );
    const messageTokens = msg.tokens ?? [];
    if (!sawToken && messageTokens.length > 0) {
      sawToken = true;
      console.info(
        `[relay:soniox] first token keys: ${Object.keys(messageTokens[0] ?? {})
          .sort()
          .join(',')}`
      );
    }
    finalTokensReceived += messageTokens.filter((token) => token.is_final).length;
    provisionalTokensReceived += messageTokens.filter((token) => !token.is_final).length;
    const nowMs = Date.now();
    if (nowMs - lastProgressLogAtMs >= 5_000) {
      lastProgressLogAtMs = nowMs;
      const progress = progressTracker.progress(nowMs, audioQueue.queuedBytes);
      const streamRms = Math.sqrt(audioSumSquares / Math.max(1, audioSampleCount));
      const streamRmsDbfs = streamRms > 0 ? 20 * Math.log10(streamRms) : Number.NEGATIVE_INFINITY;
      const wireMs = Math.round(up.bufferedAmount / PCM_BYTES_PER_MS);
      const health = classifyRelayHealth(progress, wireMs);
      const line = `[relay:soniox] progress lag=${Math.round(health.captionLagMs)}ms sent=${progress.upstreamAudioSentMs}ms total=${progress.totalAudioProcMs}ms final=${progress.finalAudioProcMs}ms queue=${progress.upstreamQueueMs}ms wire=${wireMs}ms dropped=${progress.droppedAudioMs}ms rms=${streamRmsDbfs.toFixed(1)}dBFS tokens=${finalTokensReceived}f/${provisionalTokensReceived}p cumulative`;
      if (health.status === 'ok') {
        console.info(line);
      } else {
        // Say WHICH failure this is, not just the raw counters — a live run is
        // expensive (real mic + vendor creds), so it must be decisive (LUM-0107).
        console.warn(`${line}\n[relay:soniox] UNHEALTHY (${health.status}): ${health.detail}`);
      }
    }
    let partialTail = '';
    let partialTailStartMs: number | null = null;
    let partialTailEndMs: number | null = null;
    let partialTailSpeaker: string | undefined;
    let partialTailLanguage: string | undefined;
    let sawFinalToken = false;
    for (const tok of msg.tokens ?? []) {
      const tokText = tok.text ?? '';
      if (tokText === ENDPOINT_TOKEN) {
        flush();
        continue;
      }
      const sp = tok.speaker != null && `${tok.speaker}` !== '' ? `${tok.speaker}` : undefined;
      if (tok.is_final) {
        sawFinalToken = true;
        // Close the current segment when the speaker changes, so distinct
        // speakers become distinct lines (flush uses the OLD `speaker`, set
        // below). The dedup guard in flush() prevents any double-emit; two
        // speakers' segments differ in text so they are never deduped.
        if (sp && speaker && sp !== speaker && text.trim().length > 0) {
          flush();
        }
        text += tokText;
        if (startMs === null && typeof tok.start_ms === 'number') startMs = tok.start_ms;
        if (typeof tok.end_ms === 'number') endMs = tok.end_ms;
        if (sp) speaker = sp;
        if (tok.language) language = tok.language;
      } else {
        partialTail += tokText;
        if (partialTailStartMs === null && typeof tok.start_ms === 'number') {
          partialTailStartMs = tok.start_ms;
        }
        if (typeof tok.end_ms === 'number') partialTailEndMs = tok.end_ms;
        if (sp) partialTailSpeaker = sp;
        if (tok.language) partialTailLanguage = tok.language;
      }
    }
    if (shouldFlushFinalRun(startMs, endMs, sawFinalToken)) {
      flush();
    }
    const partial = `${text}${partialTail}`.trim();
    if (partial.length > 0) {
      const partialTiming = sonioxPartialTiming(
        startMs,
        endMs,
        partialTailStartMs,
        partialTailEndMs
      );
      const partialSpeaker = speaker ?? partialTailSpeaker;
      const partialLanguage = language ?? partialTailLanguage;
      hooks.onFrame({
        t: 'partial',
        text: partial,
        ...partialTiming,
        ...(partialSpeaker ? { speaker: partialSpeaker } : {}),
        ...(partialLanguage ? { language: partialLanguage } : {}),
      });
    }
    if (msg.finished) {
      flush();
      up.close();
    }
  });

  up.on('close', () => {
    if (pumpTimer) clearTimeout(pumpTimer);
    if (!closed) {
      flush();
      closed = true;
      hooks.onClose();
    }
  });
  up.on('error', (err: Error) => {
    if (pumpTimer) clearTimeout(pumpTimer);
    if (!closed) {
      hooks.onFrame({ t: 'error', message: `soniox upstream: ${err.message}` });
      closed = true;
      hooks.onClose();
    }
  });

  return {
    pushPcm(frame: Buffer) {
      if (closed || closing) return;
      progressTracker.noteAudioReceived(frame.length);
      // Keep cold negotiation bounded to the same strict live cap. Preserving
      // more than two seconds invites a catch-up flood and makes "live" text
      // stale before the vendor has even accepted its first packet.
      const dropped = audioQueue.push(
        frame,
        ready ? MAX_UPSTREAM_QUEUE_BYTES : MAX_CONNECTING_QUEUE_BYTES
      );
      if (dropped > 0) {
        progressTracker.noteAudioDropped(dropped);
        droppedBytesSinceLog += dropped;
        const now = Date.now();
        if (now - lastDropLogAtMs >= 1_000) {
          console.warn(
            `[relay:soniox] ${phase} queue skipped ${(droppedBytesSinceLog / PCM_BYTES_PER_MS / 1000).toFixed(2)}s stale audio`
          );
          droppedBytesSinceLog = 0;
          lastDropLogAtMs = now;
        }
      }
      pump();
    },
    close() {
      if (closed || closing) return;
      closing = true;
      pump();
    },
  };
}

/**
 * Meeting transcription needs uninterrupted acoustic context. Soniox documents
 * endpoint detection as a voice-agent latency feature that finalizes early and
 * reduces diarization accuracy. Live partials already provide immediate text,
 * so meetings keep endpointing disabled and let the vendor stabilize speakers.
 */
export function sonioxMeetingConfig(apiKey: string) {
  return {
    api_key: apiKey,
    model: SONIOX_MODEL,
    // Soniox's current realtime API requires the canonical PCM identifier.
    // The legacy `s16le` spelling can yield progress-only responses.
    audio_format: 'pcm_s16le',
    sample_rate: 16000,
    num_channels: 1,
    enable_speaker_diarization: true,
    enable_language_identification: true,
    enable_endpoint_detection: false,
  };
}
