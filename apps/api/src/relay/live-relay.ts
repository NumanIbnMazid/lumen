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
const SONIOX_AUDIO_CHUNK_BYTES = 120 * PCM_BYTES_PER_MS;
// Live-measured 2026-07-15 (LUM-0101 owner session): a 2s cap rode permanently
// pinned — the 1.2x drain ceiling could never repay it — so every event-loop or
// vendor stall converted directly into DROPPED audio (2.3s lost at cold start
// alone). Dropped audio is unrecoverable: Soniox timestamps by audio position,
// so a dropped byte shifts the vendor clock forever and the span is never
// embedded. Eight seconds parks a stall RECOVERABLY (the adaptive pump below
// repays 8s in ~4s of wall clock) instead of deleting it.
const MAX_UPSTREAM_QUEUE_BYTES = 8_000 * PCM_BYTES_PER_MS;
const MAX_CONNECTING_QUEUE_BYTES = MAX_UPSTREAM_QUEUE_BYTES;
// Node's TLS socket retains ~1s while healthy, so a 1s threshold deadbands.
// But a 30s allowance let the same live session strand 11+ seconds INVISIBLY
// in the socket buffer while the vendor back-pressured (desktop saw `sent`
// frozen with an empty app queue — audio neither owned nor observable). Three
// seconds clears the healthy-idle deadband with margin while keeping backlog
// in the app queue where it is measured, reported, and drained adaptively.
const MAX_UPSTREAM_SOCKET_BUFFER_BYTES = 3_000 * PCM_BYTES_PER_MS;
const SOCKET_DRAIN_POLL_MS = 10;
const SONIOX_SEND_INTERVAL_MS = 100;
const MAX_PUMP_BURST_PACKETS = 3;
// Vendor-stall watchdog (live-measured 2026-07-15): with the relay queue at
// zero and every byte flushed, Soniox's own processing clock fell behind at a
// SUSTAINED ~0.63x realtime on a stress stream — 70s+ of caption lag that can
// never heal in-session, which users experience as "live transcription gets
// laggier and laggier". Once the vendor is 20s behind and still sinking after
// a 10s confirmation window (or has produced no progress at all for 30s of
// accepted audio), the upstream is recycled: the desktop reconnects with a
// fresh grant and a fresh vendor session that rejoins the LIVE edge. The
// unprocessed span is a bounded hole — strictly better than unbounded lag.
const VENDOR_STALL_RECYCLE_MS = 20_000;
const VENDOR_STALL_CONFIRM_MS = 10_000;
const VENDOR_SILENT_RECYCLE_MS = 30_000;

/**
 * Deadline-anchored pacing with ADAPTIVE cadence. Cruise is 120ms of audio per
 * 100ms deadline (1.2x). That ceiling proved insufficient live: timer jitter
 * alone eats the 0.2x headroom, so a backlog never drains and rides the queue
 * cap until it turns into drops. Under backlog the interval shortens so the
 * SUSTAINED drain rate scales with the deficit (up to 3x at >=1.2s queued);
 * burst counts stay small because Soniox warns that large bursts destabilize a
 * realtime session — cadence, not burst size, provides the catch-up.
 */
export function sonioxPumpPolicy(queueBytes: number): {
  intervalMs: number;
  maxBurstPackets: number;
} {
  const queueMs = Math.max(0, queueBytes) / PCM_BYTES_PER_MS;
  if (queueMs >= 1_200) {
    return { intervalMs: 40, maxBurstPackets: 6 }; // 3.0x sustained
  }
  if (queueMs >= 480) {
    return { intervalMs: 60, maxBurstPackets: 4 }; // 2.0x sustained
  }
  if (queueMs >= 240) {
    return { intervalMs: 80, maxBurstPackets: 3 }; // 1.5x sustained
  }
  return { intervalMs: SONIOX_SEND_INTERVAL_MS, maxBurstPackets: MAX_PUMP_BURST_PACKETS };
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

/** One final Soniox token as consumed by the segment assembler. */
export interface SonioxFinalTokenIn {
  text: string;
  speaker?: string | undefined;
  language?: string | undefined;
  startMs: number | null;
  endMs: number | null;
}

/** A completed segment ready to emit as a normalized `final` frame. */
export interface AssembledSegment {
  text: string;
  startMs: number | null;
  endMs: number | null;
  speaker?: string;
  language?: string;
}

// A speaker boundary inside an unlabeled run is only trusted at a silence gap
// of at least this size; without one, the whole unlabeled tail is treated as
// the NEW speaker's leading words (Soniox diarization labels lag token
// emission at turn starts — the first words of a turn arrive label-less).
const BOUNDARY_SPLIT_GAP_MS = 400;
// Bound the unlabeled tail so a label drought cannot defer flushing forever.
const MAX_PENDING_UNLABELED_MS = 3_000;

/**
 * Segment assembler with speaker-boundary correctness (LUM-0101 owner report:
 * "previous speaker's words land on the next speaker's line and vice versa").
 *
 * The old inline accumulator cut a segment ONLY when two consecutive final
 * tokens both carried (different) speaker labels. Soniox emits the first
 * token(s) of a new turn unlabeled, so those words were appended to the
 * previous speaker's segment — and once the new label arrived it overwrote the
 * whole accumulator's label, committing the previous speaker's tail under the
 * NEW speaker. Bidirectional bleed, baked into row boundaries that no
 * downstream relabel/heal can repair (rows relabel wholesale; text is frozen).
 *
 * Fix: once a segment has a speaker, unlabeled final tokens buffer in a
 * pending tail. A same-speaker label absorbs the tail; a DIFFERENT label
 * splits the tail at its largest silence gap (>= BOUNDARY_SPLIT_GAP_MS) —
 * before-gap words stay with the old speaker, after-gap words open the new
 * speaker's segment — and with no usable gap the whole tail follows the new
 * label. Endpoint/duration/teardown flushes absorb the tail (old behavior).
 */
export class SonioxSegmentAssembler {
  private text = '';
  private startMs: number | null = null;
  private endMs: number | null = null;
  private speaker: string | undefined;
  private language: string | undefined;
  private pending: SonioxFinalTokenIn[] = [];

  /** Speaker of the in-flight labeled segment (for partial captions). */
  get currentSpeaker(): string | undefined {
    return this.speaker;
  }

  get currentLanguage(): string | undefined {
    return this.language;
  }

  /** Timing of the LABELED portion — drives duration-based flushing. */
  get segmentStartMs(): number | null {
    return this.startMs;
  }

  get segmentEndMs(): number | null {
    return this.endMs;
  }

  /** Confirmed-but-unflushed text incl. the buffered tail (for partials). */
  confirmedText(): string {
    return this.text + this.pending.map((p) => p.text).join('');
  }

  confirmedStartMs(): number | null {
    return this.startMs ?? this.pending[0]?.startMs ?? null;
  }

  confirmedEndMs(): number | null {
    const lastPending = this.pending[this.pending.length - 1];
    return lastPending?.endMs ?? this.endMs;
  }

  /** Push one FINAL token; returns any segment completed by a speaker change. */
  pushFinal(tok: SonioxFinalTokenIn): AssembledSegment[] {
    if (!tok.speaker) {
      if (this.speaker === undefined) {
        // No attribution context yet — nothing to mis-attribute.
        this.append(tok);
      } else {
        this.pending.push(tok);
        if (this.pendingDurationMs() > MAX_PENDING_UNLABELED_MS) this.absorbPending();
      }
      return [];
    }
    if (this.speaker !== undefined && tok.speaker !== this.speaker) {
      const keep = this.splitPendingAtBoundary();
      for (const p of keep) this.append(p); // old speaker's side of the tail
      const moved = this.pending;
      this.pending = [];
      const flushed = this.takeSegment(); // reads the OLD speaker
      this.speaker = tok.speaker;
      for (const p of moved) this.append(p); // new speaker's leading words
      this.append(tok);
      return flushed ? [flushed] : [];
    }
    this.absorbPending();
    this.append(tok);
    this.speaker = tok.speaker;
    return [];
  }

  /** Endpoint / finished / teardown: absorb the tail and emit. */
  flush(): AssembledSegment | null {
    this.absorbPending();
    return this.takeSegment();
  }

  /**
   * Cadence flush (long finalized run): commit only the LABELED portion. The
   * pending tail may be the next speaker's unlabeled leading words — absorbing
   * it here would reintroduce the boundary bleed at flush moments.
   */
  flushLabeled(): AssembledSegment | null {
    return this.takeSegment();
  }

  private append(tok: SonioxFinalTokenIn): void {
    this.text += tok.text;
    if (this.startMs === null && tok.startMs !== null) this.startMs = tok.startMs;
    if (tok.endMs !== null) this.endMs = tok.endMs;
    if (tok.language) this.language = tok.language;
  }

  private absorbPending(): void {
    for (const p of this.pending) this.append(p);
    this.pending = [];
  }

  private pendingDurationMs(): number {
    const first = this.pending[0];
    const last = this.pending[this.pending.length - 1];
    if (!first || !last || first.startMs === null || last.endMs === null) return 0;
    return Math.max(0, last.endMs - first.startMs);
  }

  /**
   * Split the tail at its largest silence gap (>= BOUNDARY_SPLIT_GAP_MS).
   * Returns the tokens that stay with the OLD speaker; `this.pending` keeps
   * the remainder for the new one. No usable gap → everything moves.
   */
  private splitPendingAtBoundary(): SonioxFinalTokenIn[] {
    if (this.pending.length === 0) return [];
    let bestGap = 0;
    let bestIdx = 0;
    let prevEnd = this.endMs;
    for (let i = 0; i < this.pending.length; i += 1) {
      const p = this.pending[i];
      if (!p) continue;
      if (prevEnd !== null && p.startMs !== null) {
        const gap = p.startMs - prevEnd;
        if (gap > bestGap) {
          bestGap = gap;
          bestIdx = i;
        }
      }
      if (p.endMs !== null) prevEnd = p.endMs;
    }
    if (bestGap < BOUNDARY_SPLIT_GAP_MS) return [];
    const keep = this.pending.slice(0, bestIdx);
    this.pending = this.pending.slice(bestIdx);
    return keep;
  }

  private takeSegment(): AssembledSegment | null {
    const trimmed = this.text.trim();
    const seg: AssembledSegment | null =
      trimmed.length === 0
        ? null
        : {
            text: trimmed,
            startMs: this.startMs,
            endMs: this.endMs,
            ...(this.speaker ? { speaker: this.speaker } : {}),
            ...(this.language ? { language: this.language } : {}),
          };
    this.text = '';
    this.startMs = null;
    this.endMs = null;
    return seg;
  }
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
  // vendor-stall watchdog state
  let stallCandidateSinceMs: number | null = null;
  let stallLagAtCandidateMs = 0;

  // in-flight segment (speaker-boundary-safe token assembly)
  const assembler = new SonioxSegmentAssembler();
  const progressTracker = new SonioxProgressTracker();
  // Last committed final — guards against a duplicate flush (two endpoint signals
  // for one utterance) emitting the same segment twice.
  let lastFinalText = '';
  let lastFinalStart = -1;

  const emitSegment = (seg: AssembledSegment | null) => {
    if (!seg) return;
    const start = seg.startMs ?? 0;
    const norm = normalizeForDedup(seg.text);
    // Same near-identical content at ~the same start = a duplicate flush (e.g. a
    // second endpoint signal, or an incremental vs endpoint-capitalized copy).
    // Compare case/punctuation-insensitively so "Feeling..." vs "feeling..." dedup.
    if (norm === lastFinalText && Math.abs(start - lastFinalStart) < 1500) {
      console.debug(`[relay:soniox] skipped duplicate final @${start}ms: ${seg.text.slice(0, 40)}`);
      return;
    }
    lastFinalText = norm;
    lastFinalStart = start;
    hooks.onFrame({
      t: 'final',
      text: seg.text,
      startMs: start,
      endMs: seg.endMs ?? start,
      progress: progressTracker.progress(Date.now(), audioQueue.queuedBytes),
      ...(seg.speaker ? { speaker: seg.speaker } : {}),
      ...(seg.language ? { language: seg.language } : {}),
    });
  };

  const flush = () => {
    emitSegment(assembler.flush());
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
    // Vendor-stall watchdog: recycle a session whose processing clock cannot
    // keep up (see VENDOR_STALL_RECYCLE_MS). Only armed once the vendor has
    // shown SOME progress, so a cold handshake never false-triggers; a fully
    // silent vendor is handled by the separate 30s no-progress guard.
    {
      const p = progressTracker.progress(Date.now(), audioQueue.queuedBytes);
      const recycle = (why: string) => {
        console.error(`[relay:soniox] ${why} — recycling live session`);
        hooks.onFrame({ t: 'error', message: `vendor stalled: ${why} — recycling live session` });
        up.close();
      };
      if (p.totalAudioProcMs === 0) {
        if (!closing && p.upstreamAudioSentMs >= VENDOR_SILENT_RECYCLE_MS) {
          recycle(
            `no vendor progress after ${Math.round(p.upstreamAudioSentMs / 1000)}s of accepted audio`
          );
          return;
        }
      } else if (!closing) {
        const vendorLagMs = Math.max(0, p.upstreamAudioSentMs - p.totalAudioProcMs);
        const nowWatchMs = Date.now();
        if (vendorLagMs < VENDOR_STALL_RECYCLE_MS) {
          stallCandidateSinceMs = null;
        } else if (stallCandidateSinceMs === null) {
          stallCandidateSinceMs = nowWatchMs;
          stallLagAtCandidateMs = vendorLagMs;
          console.warn(
            `[relay:soniox] vendor processing ${Math.round(vendorLagMs / 1000)}s behind — watching for sustained stall`
          );
        } else if (nowWatchMs - stallCandidateSinceMs >= VENDOR_STALL_CONFIRM_MS) {
          if (vendorLagMs > stallLagAtCandidateMs) {
            recycle(
              `vendor processing ${Math.round(vendorLagMs / 1000)}s behind live and still growing`
            );
            return;
          }
          // Lag stopped growing — re-arm and keep watching.
          stallCandidateSinceMs = nowWatchMs;
          stallLagAtCandidateMs = vendorLagMs;
        }
      }
    }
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
      console.info(
        `[relay:soniox] progress sent=${progress.upstreamAudioSentMs}ms total=${progress.totalAudioProcMs}ms final=${progress.finalAudioProcMs}ms queue=${progress.upstreamQueueMs}ms wire=${Math.round(up.bufferedAmount / PCM_BYTES_PER_MS)}ms dropped=${progress.droppedAudioMs}ms rms=${streamRmsDbfs.toFixed(1)}dBFS tokens=${finalTokensReceived}f/${provisionalTokensReceived}p cumulative`
      );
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
        // The assembler owns segment cutting: it buffers unlabeled boundary
        // tokens and closes the previous speaker's segment when a label flip
        // proves a turn change, so neither side's words leak across the cut.
        for (const seg of assembler.pushFinal({
          text: tokText,
          speaker: sp,
          language: tok.language,
          startMs: typeof tok.start_ms === 'number' ? tok.start_ms : null,
          endMs: typeof tok.end_ms === 'number' ? tok.end_ms : null,
        })) {
          emitSegment(seg);
        }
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
    if (shouldFlushFinalRun(assembler.segmentStartMs, assembler.segmentEndMs, sawFinalToken)) {
      emitSegment(assembler.flushLabeled());
    }
    const partial = `${assembler.confirmedText()}${partialTail}`.trim();
    if (partial.length > 0) {
      const partialTiming = sonioxPartialTiming(
        assembler.confirmedStartMs(),
        assembler.confirmedEndMs(),
        partialTailStartMs,
        partialTailEndMs
      );
      const partialSpeaker = assembler.currentSpeaker ?? partialTailSpeaker;
      const partialLanguage = assembler.currentLanguage ?? partialTailLanguage;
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
      // Cold negotiation shares the recoverable 8s cap: the opening words of a
      // meeting arrive during the handshake, and deleting them left permanent
      // transcript holes (2.3s measured on a live cold start). The adaptive
      // pump repays the connect backlog within seconds once streaming starts.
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
