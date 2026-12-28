import type { KeyObject } from 'node:crypto';
import type { IncomingMessage, Server } from 'node:http';
import type { Duplex } from 'node:stream';
import { DEFAULT_SONIOX_ENDPOINTING, type SonioxEndpointing } from '@lumen/shared-contracts';
import { type ClientOptions, WebSocket, WebSocketServer } from 'ws';
import { type RelayTicketClaims, verifyRelayTicket } from '../providers/live-provisioning.js';
import { openAssemblyAiUpstream } from './assemblyai-upstream.js';
import { openMetaUpstream } from './meta-upstream.js';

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
const MAX_LEXICAL_EVIDENCE_UNITS_PER_SEGMENT = 512;
const MAX_DESKTOP_CLIENT_MESSAGE_BYTES = 64 * 1024;
const MAX_SONIOX_UPSTREAM_MESSAGE_BYTES = 1024 * 1024;

const RELAY_FINAL_BOUNDARY_REASONS = ['storage', 'endpoint', 'speaker_change', 'finished'] as const;
const RELAY_SPEAKER_BOUNDARY_STABILITIES = ['provisional', 'final'] as const;
const MAX_SONIOX_COMPARISON_LABEL_BYTES = 64;

export type RelayFinalBoundaryReason = (typeof RELAY_FINAL_BOUNDARY_REASONS)[number];
export type RelaySpeakerBoundaryStability = (typeof RELAY_SPEAKER_BOUNDARY_STABILITIES)[number];
export type SonioxFinalFlushTrigger = 'duration_cap' | 'endpoint' | 'speaker_change' | 'finished';

export interface RelayLexicalEvidence {
  text: string;
  startMs: number;
  endMs: number;
  score?: number;
}

/** Normalized frame sent down to the desktop relay client. */
export type RelayDownFrame =
  | { t: 'ready' }
  | {
      t: 'partial';
      sourceTurnId?: string;
      text: string;
      speaker?: string;
      language?: string;
      startMs?: number;
      endMs?: number;
    }
  | {
      t: 'final';
      sourceTurnId?: string;
      text: string;
      speaker?: string;
      language?: string;
      startMs: number;
      endMs: number;
      boundaryReason: RelayFinalBoundaryReason;
      confidence?: number;
      lexicalEvidence?: RelayLexicalEvidence[];
      /** Provider attribution spans; approximate clocks are never word timestamps. */
      speakerSegments?: Array<{ startMs: number; endMs: number; speaker?: string }>;
      progress?: SonioxRelayProgress;
    }
  | {
      t: 'speaker_boundary';
      boundaryReason: 'speaker_change';
      boundaryStability: RelaySpeakerBoundaryStability;
      observationSequence: number;
      atMs: number;
    }
  | {
      t: 'speaker_revision';
      sourceTurnId: string;
      segments: Array<{ startMs: number; endMs: number; speaker?: string }>;
    }
  | { t: 'complete'; progress?: SonioxRelayProgress }
  | { t: 'error'; message: string; code?: string };

export function sonioxFinalBoundaryReason(
  trigger: SonioxFinalFlushTrigger
): RelayFinalBoundaryReason {
  return trigger === 'duration_cap' ? 'storage' : trigger;
}

export function isRelayFinalBoundaryReason(value: unknown): value is RelayFinalBoundaryReason {
  return RELAY_FINAL_BOUNDARY_REASONS.some((reason) => reason === value);
}

export function serializeRelayDownFrame(frame: RelayDownFrame): string {
  if (frame.t === 'final' && !isRelayFinalBoundaryReason(frame.boundaryReason)) {
    throw new TypeError('invalid relay final boundary');
  }
  if (frame.t === 'speaker_boundary' && !isRelaySpeakerBoundaryFrame(frame)) {
    throw new TypeError('invalid relay speaker boundary');
  }
  return JSON.stringify(frame);
}

function isRelaySpeakerBoundaryFrame(
  frame: unknown
): frame is Extract<RelayDownFrame, { t: 'speaker_boundary' }> {
  if (!frame || typeof frame !== 'object') return false;
  const value = frame as Record<string, unknown>;
  const allowed = new Set([
    't',
    'boundaryReason',
    'boundaryStability',
    'observationSequence',
    'atMs',
  ]);
  return (
    Object.keys(value).every((key) => allowed.has(key)) &&
    value.t === 'speaker_boundary' &&
    value.boundaryReason === 'speaker_change' &&
    RELAY_SPEAKER_BOUNDARY_STABILITIES.some((stability) => stability === value.boundaryStability) &&
    Number.isSafeInteger(value.observationSequence) &&
    (value.observationSequence as number) > 0 &&
    Number.isSafeInteger(value.atMs) &&
    (value.atMs as number) >= 0
  );
}

type SonioxBoundaryFrame = Extract<RelayDownFrame, { t: 'speaker_boundary' }>;

interface PendingSonioxSpeakerTransition {
  oldSpeaker: string;
  newSpeaker: string;
  atMs: number;
  lastObservationSequence: number;
}

type SonioxFinalEffect = 'seed' | 'same' | 'change';
type SonioxProvisionalEffect = 'same' | 'start' | 'confirm';

interface ValidatedSonioxCandidate<Effect> {
  effect: Effect;
  effectiveAtMs: number | null;
}

function boundedSonioxComparisonLabel(value: string | undefined): string | undefined {
  const label = value?.trim();
  return label && label.length <= MAX_SONIOX_COMPARISON_LABEL_BYTES && /^[\x20-\x7e]+$/.test(label)
    ? label
    : undefined;
}

/** Label-free finalized transition cut, symmetric with direct Soniox. */
export function sonioxFinalBoundaryAtMs(
  previousFinalEndMs: number | null | undefined,
  currentFinalStartMs: number | null | undefined
): number | null {
  for (const candidate of [previousFinalEndMs, currentFinalStartMs]) {
    if (Number.isSafeInteger(candidate) && (candidate as number) >= 0) return candidate as number;
  }
  return null;
}

function validatedSonioxBoundaryAtMs(
  ...candidates: Array<number | null | undefined>
): number | null | undefined {
  for (const candidate of candidates) {
    if (candidate == null) continue;
    if (!Number.isSafeInteger(candidate) || candidate <= 0) return undefined;
    return candidate;
  }
  return null;
}

/**
 * Reconnect-local comparison state for Soniox speaker transitions. Labels stay
 * inside this adapter; returned controls contain timing and stability only.
 */
export class SonioxSpeakerBoundaryTracker {
  private responseSequence = 0;
  private lastFinalSpeaker: string | undefined;
  private pending: PendingSonioxSpeakerTransition | undefined;
  private lastRouteClockMs: number | undefined;
  private lastAcceptedCutMs: number | undefined;
  private admissionOpen = true;

  beginResponse(): number {
    if (!this.admissionOpen || this.responseSequence >= Number.MAX_SAFE_INTEGER) {
      this.admissionOpen = false;
      return 0;
    }
    this.responseSequence += 1;
    return this.responseSequence;
  }

  private isClockCandidateValid(clockMs: number, atMs: number | null): boolean {
    if (
      !this.admissionOpen ||
      !Number.isSafeInteger(clockMs) ||
      clockMs < 0 ||
      (this.lastRouteClockMs != null && clockMs < this.lastRouteClockMs)
    ) {
      return false;
    }
    if (atMs != null) {
      if (
        !Number.isSafeInteger(atMs) ||
        atMs <= 0 ||
        clockMs > Number.MAX_SAFE_INTEGER - 250 ||
        atMs < Math.max(0, clockMs - 12_000) ||
        atMs > clockMs + 250 ||
        (this.lastAcceptedCutMs != null && atMs < this.lastAcceptedCutMs)
      ) {
        return false;
      }
    }
    return true;
  }

  private commitClockCandidate(clockMs: number, atMs: number | null): void {
    if (atMs != null) this.lastAcceptedCutMs = atMs;
    this.lastRouteClockMs = clockMs;
  }

  private validateFinalCandidate(
    observationSequence: number,
    next: string,
    rawAtMs: number | null | undefined
  ): ValidatedSonioxCandidate<SonioxFinalEffect> | undefined {
    if (observationSequence <= 0 || observationSequence > this.responseSequence) return undefined;
    const previous = this.lastFinalSpeaker;
    if (!previous) {
      return rawAtMs === undefined ? undefined : { effect: 'seed', effectiveAtMs: rawAtMs };
    }
    if (next === previous) {
      return rawAtMs === undefined ? undefined : { effect: 'same', effectiveAtMs: rawAtMs };
    }
    const effectiveAtMs =
      this.pending?.oldSpeaker === previous && this.pending.newSpeaker === next
        ? this.pending.atMs
        : rawAtMs;
    return effectiveAtMs == null ? undefined : { effect: 'change', effectiveAtMs };
  }

  private validateProvisionalCandidate(
    observationSequence: number,
    next: string,
    rawAtMs: number | null | undefined
  ): ValidatedSonioxCandidate<SonioxProvisionalEffect> | undefined {
    if (observationSequence <= 0 || observationSequence > this.responseSequence) return undefined;
    const previous = this.lastFinalSpeaker;
    if (!previous) return undefined;
    if (next === previous) {
      return rawAtMs === undefined ? undefined : { effect: 'same', effectiveAtMs: rawAtMs };
    }
    if (this.pending?.oldSpeaker === previous && this.pending.newSpeaker === next) {
      return observationSequence > this.pending.lastObservationSequence
        ? { effect: 'confirm', effectiveAtMs: this.pending.atMs }
        : undefined;
    }
    return rawAtMs == null ? undefined : { effect: 'start', effectiveAtMs: rawAtMs };
  }

  private applyFinalCandidate(
    candidate: ValidatedSonioxCandidate<SonioxFinalEffect>,
    observationSequence: number,
    next: string
  ): SonioxBoundaryFrame[] {
    if (candidate.effect === 'seed') {
      this.lastFinalSpeaker = next;
      this.pending = undefined;
      return [];
    }
    if (candidate.effect === 'same') {
      this.pending = undefined;
      return [];
    }
    this.lastFinalSpeaker = next;
    this.pending = undefined;
    return this.frame('final', observationSequence, candidate.effectiveAtMs);
  }

  private applyProvisionalCandidate(
    candidate: ValidatedSonioxCandidate<SonioxProvisionalEffect>,
    observationSequence: number,
    next: string
  ): SonioxBoundaryFrame[] {
    if (candidate.effect === 'same') {
      this.pending = undefined;
      return [];
    }
    if (candidate.effect === 'confirm') {
      const pending = this.pending as PendingSonioxSpeakerTransition;
      pending.lastObservationSequence = observationSequence;
      return this.frame('provisional', observationSequence, pending.atMs);
    }
    const previous = this.lastFinalSpeaker as string;
    const atMs = candidate.effectiveAtMs as number;
    this.pending = {
      oldSpeaker: previous,
      newSpeaker: next,
      atMs,
      lastObservationSequence: observationSequence,
    };
    return this.frame('provisional', observationSequence, atMs);
  }

  observeFinalAtClock(
    observationSequence: number,
    speaker: string | undefined,
    previousFinalEndMs: number | null | undefined,
    currentFinalStartMs: number | null | undefined,
    clockMs: number
  ): SonioxBoundaryFrame[] {
    const next = boundedSonioxComparisonLabel(speaker);
    if (
      !next ||
      !Number.isSafeInteger(observationSequence) ||
      observationSequence <= 0 ||
      observationSequence > this.responseSequence
    ) {
      return [];
    }
    const rawAtMs = validatedSonioxBoundaryAtMs(previousFinalEndMs, currentFinalStartMs);
    const candidate = this.validateFinalCandidate(observationSequence, next, rawAtMs);
    if (!candidate || !this.isClockCandidateValid(clockMs, candidate.effectiveAtMs)) {
      return [];
    }
    this.commitClockCandidate(clockMs, candidate.effectiveAtMs);
    return this.applyFinalCandidate(candidate, observationSequence, next);
  }

  observeProvisionalAtClock(
    observationSequence: number,
    speaker: string | undefined,
    previousFinalEndMs: number | null | undefined,
    currentProvisionalStartMs: number | null | undefined,
    clockMs: number
  ): SonioxBoundaryFrame[] {
    const next = boundedSonioxComparisonLabel(speaker);
    if (
      !next ||
      !Number.isSafeInteger(observationSequence) ||
      observationSequence <= 0 ||
      observationSequence > this.responseSequence
    ) {
      return [];
    }
    const rawAtMs = validatedSonioxBoundaryAtMs(previousFinalEndMs, currentProvisionalStartMs);
    const candidate = this.validateProvisionalCandidate(observationSequence, next, rawAtMs);
    if (!candidate || !this.isClockCandidateValid(clockMs, candidate.effectiveAtMs)) {
      return [];
    }
    this.commitClockCandidate(clockMs, candidate.effectiveAtMs);
    return this.applyProvisionalCandidate(candidate, observationSequence, next);
  }

  observeFinal(
    observationSequence: number,
    speaker: string | undefined,
    oldSegmentEndMs: number | null | undefined
  ): SonioxBoundaryFrame[] {
    const next = boundedSonioxComparisonLabel(speaker);
    if (!next || !Number.isSafeInteger(observationSequence)) return [];
    const rawAtMs = validatedSonioxBoundaryAtMs(oldSegmentEndMs);
    const candidate = this.validateFinalCandidate(observationSequence, next, rawAtMs);
    if (!candidate) return [];
    return this.applyFinalCandidate(candidate, observationSequence, next);
  }

  observeProvisional(
    observationSequence: number,
    speaker: string | undefined,
    oldSegmentEndMs: number | null | undefined
  ): SonioxBoundaryFrame[] {
    const next = boundedSonioxComparisonLabel(speaker);
    if (!next || !Number.isSafeInteger(observationSequence)) return [];
    const rawAtMs = validatedSonioxBoundaryAtMs(oldSegmentEndMs);
    const candidate = this.validateProvisionalCandidate(observationSequence, next, rawAtMs);
    if (!candidate) return [];
    return this.applyProvisionalCandidate(candidate, observationSequence, next);
  }

  private frame(
    stability: RelaySpeakerBoundaryStability,
    observationSequence: number,
    atMs: number | null | undefined
  ): SonioxBoundaryFrame[] {
    if (!Number.isSafeInteger(atMs) || (atMs as number) < 0) return [];
    return [
      {
        t: 'speaker_boundary',
        boundaryReason: 'speaker_change',
        boundaryStability: stability,
        observationSequence,
        atMs: atMs as number,
      },
    ];
  }
}

export function relayInboundPayloadLimits(): {
  desktopClientBytes: number;
  sonioxUpstreamBytes: number;
} {
  return {
    desktopClientBytes: MAX_DESKTOP_CLIENT_MESSAGE_BYTES,
    sonioxUpstreamBytes: MAX_SONIOX_UPSTREAM_MESSAGE_BYTES,
  };
}

export function isRelayInboundPayloadAllowed(byteLength: number, limitBytes: number): boolean {
  return (
    Number.isSafeInteger(byteLength) &&
    byteLength >= 0 &&
    Number.isSafeInteger(limitBytes) &&
    limitBytes >= 0 &&
    byteLength <= limitBytes
  );
}

/** A vendor upstream: holds the key, ingests PCM, emits normalized frames. */
export interface RelayUpstream {
  pushPcm(frame: Buffer): void;
  close(): void;
  /** Downstream disappeared; release resources without waiting for final results. */
  abort?(): void;
}

export interface RelayUpstreamHooks {
  /** The vendor configuration is flushed and it can now accept paced PCM. */
  onReady(): void;
  onFrame(frame: RelayDownFrame): void;
  onClose(): void;
}

export interface SonioxRelayProgress {
  /** Audio accepted from the desktop relay, derived from 16 kHz mono PCM bytes. */
  relayAudioReceivedMs: number;
  /** Audio handed to the Soniox WebSocket for transport. */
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

export function stableRelayErrorCode(provider: string, rawKind: unknown): string {
  const raw = typeof rawKind === 'string' || typeof rawKind === 'number' ? `${rawKind}` : 'error';
  const candidate = raw.trim().toLowerCase();
  const kind = /^[a-z0-9_-]{1,64}$/.test(candidate) ? candidate : 'error';
  return `${provider}:${kind}`;
}

/** Segment-scoped provider-native confidence; malformed/missing is not zero. */
export class ProviderConfidenceAccumulator {
  private sum = 0;
  private count = 0;

  observe(value: unknown): void {
    if (typeof value === 'number' && Number.isFinite(value) && value >= 0 && value <= 1) {
      this.sum += value;
      this.count += 1;
    }
  }

  value(): number | undefined {
    return this.count > 0 ? this.sum / this.count : undefined;
  }

  reset(): void {
    this.sum = 0;
    this.count = 0;
  }
}

export function sonioxLexicalEvidenceFromFinalToken(token: {
  text?: string;
  start_ms?: number;
  end_ms?: number;
  confidence?: number;
}): RelayLexicalEvidence | undefined {
  if (
    typeof token.text !== 'string' ||
    token.text.trim().length === 0 ||
    [...token.text].length > 128 ||
    typeof token.start_ms !== 'number' ||
    !Number.isFinite(token.start_ms) ||
    token.start_ms < 0 ||
    typeof token.end_ms !== 'number' ||
    !Number.isFinite(token.end_ms) ||
    token.end_ms < token.start_ms
  ) {
    return undefined;
  }
  const score =
    typeof token.confidence === 'number' &&
    Number.isFinite(token.confidence) &&
    token.confidence >= 0 &&
    token.confidence <= 1
      ? token.confidence
      : undefined;
  return {
    text: token.text,
    startMs: token.start_ms,
    endMs: token.end_ms,
    ...(score !== undefined ? { score } : {}),
  };
}

export interface LiveRelayDeps {
  sonioxApiKey: string | null;
  assemblyAiApiKey?: string | null;
  metaApiKey?: string | null;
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
  const wss = new WebSocketServer({
    noServer: true,
    maxPayload: MAX_DESKTOP_CLIENT_MESSAGE_BYTES,
  });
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
    if (ws.readyState === WebSocket.OPEN) ws.send(serializeRelayDownFrame(f));
  };

  let upstream: RelayUpstream | null;
  try {
    upstream = openUpstream(claims, deps, {
      onReady: () => send({ t: 'ready' }),
      onFrame: send,
      onClose: () => ws.close(),
    });
  } catch {
    send({
      t: 'error',
      message: 'The speech provider could not start.',
      code: 'relay:upstream_start_failed',
    });
    ws.close();
    return;
  }
  if (!upstream) {
    send({
      t: 'error',
      message: `no relay upstream for vendor ${claims.vendor}`,
      code: 'relay:no_upstream',
    });
    ws.close();
    return;
  }

  ws.on('message', (data: Buffer, isBinary: boolean) => {
    if (!isRelayInboundPayloadAllowed(data.length, MAX_DESKTOP_CLIENT_MESSAGE_BYTES)) {
      ws.close(1009, 'relay payload too large');
      (upstream.abort ?? upstream.close)();
      return;
    }
    // Desktop sends raw 16 kHz mono PCM as binary frames. Ignore any text.
    if (isBinary && data.length === 0) upstream.close();
    else if (isBinary) upstream.pushPcm(data);
  });
  ws.on('close', () => (upstream.abort ?? upstream.close)());
  ws.on('error', () => (upstream.abort ?? upstream.close)());
}

/** Registry seam: map a server-proxy vendor to its upstream adapter. */
function openUpstream(
  claims: RelayTicketClaims,
  deps: LiveRelayDeps,
  hooks: RelayUpstreamHooks
): RelayUpstream | null {
  if (claims.vendor === 'assemblyai') {
    if (!deps.assemblyAiApiKey) return null;
    return openAssemblyAiUpstream(deps.assemblyAiApiKey, hooks, {
      diarizationEnabled: claims.speakerIdentitySource === 'vendor',
      languageHints: claims.language ? [claims.language] : [],
    });
  }
  if (claims.vendor === 'meta') {
    if (!deps.metaApiKey) return null;
    return openMetaUpstream(deps.metaApiKey, hooks, {
      diarization: claims.speakerIdentitySource === 'vendor',
      ...(claims.language ? { language: claims.language } : {}),
    });
  }
  if (claims.vendor === 'soniox') {
    if (!deps.sonioxApiKey) return null;
    return openSonioxUpstream(deps.sonioxApiKey, hooks, claims.sonioxEndpointing);
  }
  return null;
}

/** Case/punctuation/whitespace-insensitive key for duplicate-final detection. */
function normalizeForDedup(s: string): string {
  return s.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, '');
}

const SONIOX_WS_URL = 'wss://stt-rt.soniox.com/transcribe-websocket';
const SONIOX_MODEL = 'stt-rt-v6';

/**
 * How the relay opens its Soniox connection: the key goes with the connection,
 * in the Authorization header, as Soniox's "Migrate WebSocket authentication"
 * guide asks (read 2026-10-14, LUM-0337). Never also in the protocols list:
 * Soniox refuses a connection that sends both.
 */
export function sonioxUpstreamOptions(apiKey: string): ClientOptions {
  return {
    handshakeTimeout: 8_000,
    maxPayload: MAX_SONIOX_UPSTREAM_MESSAGE_BYTES,
    headers: { Authorization: `Bearer ${apiKey}` },
  };
}
const ENDPOINT_TOKEN = '<end>';
const FINALIZE_TOKEN = '<fin>';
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
// The managed primary route uses Soniox's temporary-key direct stream. Keep the
// relay fallback lossless within a finite recovery window: deleting PCM shifts
// later vendor timestamps away from the desktop capture clock and corrupts
// local speaker-attribution windows even after transport heals.
// Sixty seconds of mono PCM is 1.92 MB per authenticated connection.
const MAX_UPSTREAM_QUEUE_BYTES = 60_000 * PCM_BYTES_PER_MS;
const MAX_CONNECTING_QUEUE_BYTES = MAX_UPSTREAM_QUEUE_BYTES;
// A one-second allowance previously created a deadband around a healthy
// typical TLS buffer, but a large hidden allowance masks failures from the
// application queue. Three seconds leaves healthy margin
// while keeping backpressure observable and recoverable in the app queue.
const MAX_UPSTREAM_SOCKET_BUFFER_BYTES = 3_000 * PCM_BYTES_PER_MS;
const SOCKET_DRAIN_POLL_MS = 10;
const SONIOX_SEND_INTERVAL_MS = 100;
const MAX_PUMP_BURST_PACKETS = 3;

/** Observable policy seam for regression tests and relay health diagnostics. */
export function sonioxRelayBufferLimits(): {
  applicationQueueMs: number;
  socketBufferMs: number;
} {
  return {
    applicationQueueMs: MAX_UPSTREAM_QUEUE_BYTES / PCM_BYTES_PER_MS,
    socketBufferMs: MAX_UPSTREAM_SOCKET_BUFFER_BYTES / PCM_BYTES_PER_MS,
  };
}

/**
 * Keep fallback-relay traffic at a near-realtime cadence. Soniox explicitly
 * warns that large bursts of queued audio may close a realtime connection, so
 * queue pressure may increase only the bounded per-turn catch-up after an
 * event-loop delay; it must not turn into a sustained 2–3x upload rate.
 */
export function sonioxPumpPolicy(queueBytes: number): {
  intervalMs: number;
  maxBurstPackets: number;
} {
  const queueMs = Math.max(0, queueBytes) / PCM_BYTES_PER_MS;
  if (queueMs >= 1_200) {
    return { intervalMs: SONIOX_SEND_INTERVAL_MS, maxBurstPackets: 6 };
  }
  if (queueMs >= 480) {
    return { intervalMs: SONIOX_SEND_INTERVAL_MS, maxBurstPackets: 4 };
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

export function sonioxFinalizeControlText(): string {
  return JSON.stringify({ type: 'finalize' });
}

/**
 * A vendor can have finalized words for one speaker and provisional words for
 * the next in the same response. Treat that as a turn boundary immediately;
 * otherwise the live UI appends the new speaker's words to the prior row and
 * later rewrites it when final labels arrive.
 */
export function partialCrossesSpeakerBoundary(
  finalizedSpeaker: string | undefined,
  provisionalSpeaker: string | undefined
): boolean {
  return Boolean(finalizedSpeaker && provisionalSpeaker && finalizedSpeaker !== provisionalSpeaker);
}

/**
 * Soniox upstream: holds the key, streams PCM, and does the vendor-specific
 * segmentation (accumulate final tokens; flush on `<end>`, speaker change, or a
 * long-enough already-final run) so the desktop receives clean partial/final frames.
 */
function openSonioxUpstream(
  apiKey: string,
  hooks: RelayUpstreamHooks,
  endpointing?: SonioxEndpointing
): RelayUpstream {
  const up = new WebSocket(SONIOX_WS_URL, sonioxUpstreamOptions(apiKey));
  const audioQueue = new SonioxPcmQueue();
  let ready = false;
  let closed = false;
  let closing = false;
  let endSent = false;
  let completionSent = false;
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
  const confidence = new ProviderConfidenceAccumulator();
  let lexicalEvidence: RelayLexicalEvidence[] = [];
  const progressTracker = new SonioxProgressTracker();
  // Last committed final — guards against a duplicate flush (two endpoint signals
  // for one utterance) emitting the same segment twice.
  let lastFinalText = '';
  let lastFinalStart = -1;
  let lastStorageFinal: Extract<RelayDownFrame, { t: 'final' }> | null = null;
  const speakerBoundaries = new SonioxSpeakerBoundaryTracker();

  const resetSegment = (keepSpeaker: boolean) => {
    text = '';
    startMs = endMs = null;
    if (!keepSpeaker) {
      speaker = undefined;
      language = undefined;
    }
    confidence.reset();
    lexicalEvidence = [];
  };

  const promoteStorageFinalBoundary = (reason: RelayFinalBoundaryReason): boolean => {
    if (reason === 'storage' || !lastStorageFinal) return false;
    const closingFrame = {
      ...lastStorageFinal,
      boundaryReason: reason,
      progress: progressTracker.progress(Date.now(), audioQueue.queuedBytes),
    };
    hooks.onFrame(closingFrame);
    lastStorageFinal = null;
    return true;
  };

  const flush = (trigger: SonioxFinalFlushTrigger) => {
    const boundaryReason = sonioxFinalBoundaryReason(trigger);
    const trimmed = text.trim();
    if (trimmed.length === 0) {
      promoteStorageFinalBoundary(boundaryReason);
      resetSegment(boundaryReason === 'storage');
      return;
    }
    const start = startMs ?? 0;
    const norm = normalizeForDedup(trimmed);
    // Same near-identical content at ~the same start = a duplicate flush (e.g. a
    // second endpoint signal, or an incremental vs endpoint-capitalized copy).
    // Compare case/punctuation-insensitively so "Feeling..." vs "feeling..." dedup.
    if (norm === lastFinalText && Math.abs(start - lastFinalStart) < 1500) {
      console.debug(`[relay:soniox] skipped duplicate final @${start}ms: ${trimmed.slice(0, 40)}`);
      promoteStorageFinalBoundary(boundaryReason);
      resetSegment(boundaryReason === 'storage');
      return;
    }
    lastFinalText = norm;
    lastFinalStart = start;
    const nativeConfidence = confidence.value();
    const finalFrame: Extract<RelayDownFrame, { t: 'final' }> = {
      t: 'final',
      text: trimmed,
      startMs: start,
      endMs: endMs ?? start,
      boundaryReason,
      progress: progressTracker.progress(Date.now(), audioQueue.queuedBytes),
      ...(speaker ? { speaker } : {}),
      ...(language ? { language } : {}),
      ...(nativeConfidence !== undefined ? { confidence: nativeConfidence } : {}),
      ...(lexicalEvidence.length > 0 ? { lexicalEvidence } : {}),
    };
    hooks.onFrame(finalFrame);
    lastStorageFinal = boundaryReason === 'storage' ? finalFrame : null;
    resetSegment(boundaryReason === 'storage');
  };

  const fail = (message: string, code?: string) => {
    if (closed) return;
    hooks.onFrame({ t: 'error', message, ...(code ? { code } : {}) });
    closed = true;
    hooks.onClose();
  };

  const complete = () => {
    if (completionSent || closed) return;
    flush('finished');
    completionSent = true;
    hooks.onFrame({
      t: 'complete',
      progress: progressTracker.progress(Date.now(), audioQueue.queuedBytes),
    });
    up.close();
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
          up.send(sonioxFinalizeControlText(), (err) => {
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
      // `ws.send` accepts the chunk into the transport synchronously. Count it
      // here rather than in the callback: callback delivery is also delayed by
      // the same event-loop stalls we are diagnosing and made the progress
      // clock falsely appear tens of seconds behind.
      progressTracker.noteAudioSent(chunk.length);
      up.send(chunk, (err) => {
        if (err) {
          fail(`soniox audio send: ${err.message}`);
        }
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
    up.send(JSON.stringify(sonioxMeetingConfig(endpointing)), (err) => {
      if (err) {
        fail(`soniox config send: ${err.message}`);
        return;
      }
      ready = true;
      phase = 'streaming';
      console.info('[relay:soniox] config flushed; audio pump ready');
      // Do not make the desktop guess from the relay WebSocket's open event:
      // its audio must wait until this vendor configuration is actually on the
      // wire. The desktop keeps a bounded capture buffer and releases it at a
      // paced 1.2× rate, avoiding both the cold-start loss and a catch-up burst.
      hooks.onReady();
      pump();
    });
  });

  up.on('message', (raw: Buffer) => {
    if (!isRelayInboundPayloadAllowed(raw.length, MAX_SONIOX_UPSTREAM_MESSAGE_BYTES)) {
      fail('soniox response exceeded relay payload limit', 'soniox:response_too_large');
      up.close();
      return;
    }
    let msg: {
      tokens?: Array<{
        text?: string;
        is_final?: boolean;
        speaker?: string | number;
        language?: string;
        start_ms?: number;
        end_ms?: number;
        confidence?: number;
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
    const observationSequence = speakerBoundaries.beginResponse();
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
        code: stableRelayErrorCode('soniox', msg.error_type ?? msg.error_code),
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
    const progress = progressTracker.progress(nowMs, audioQueue.queuedBytes);
    if (nowMs - lastProgressLogAtMs >= 5_000) {
      lastProgressLogAtMs = nowMs;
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
        flush('endpoint');
        continue;
      }
      if (tokText === FINALIZE_TOKEN) {
        complete();
        return;
      }
      const sp = tok.speaker != null && `${tok.speaker}` !== '' ? `${tok.speaker}` : undefined;
      if (tok.is_final) {
        sawFinalToken = true;
        // Close the current segment when the speaker changes, so distinct
        // speakers become distinct lines (flush uses the OLD `speaker`, set
        // below). The dedup guard in flush() prevents any double-emit; two
        // speakers' segments differ in text so they are never deduped.
        if (sp && speaker && sp !== speaker) {
          for (const frame of speakerBoundaries.observeFinalAtClock(
            observationSequence,
            sp,
            endMs,
            tok.start_ms,
            progress.upstreamAudioSentMs
          )) {
            hooks.onFrame(frame);
          }
          flush('speaker_change');
        } else if (sp) {
          // Establish/update comparison state even when this token did not
          // close a transcript segment. No label leaves the adapter.
          for (const frame of speakerBoundaries.observeFinalAtClock(
            observationSequence,
            sp,
            endMs,
            tok.start_ms,
            progress.upstreamAudioSentMs
          )) {
            hooks.onFrame(frame);
          }
        }
        text += tokText;
        if (startMs === null && typeof tok.start_ms === 'number') startMs = tok.start_ms;
        if (typeof tok.end_ms === 'number') endMs = tok.end_ms;
        if (sp) speaker = sp;
        if (tok.language) language = tok.language;
        confidence.observe(tok.confidence);
        const evidence = sonioxLexicalEvidenceFromFinalToken(tok);
        if (evidence && lexicalEvidence.length < MAX_LEXICAL_EVIDENCE_UNITS_PER_SEGMENT) {
          lexicalEvidence.push(evidence);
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
    // Boundary comparison is independent of transcript/UI flush state. A
    // provisional speaker-change flush clears `speaker`, but a later response
    // must still be able to repeat/confirm the adapter-local pending change.
    for (const frame of speakerBoundaries.observeProvisionalAtClock(
      observationSequence,
      partialTailSpeaker,
      endMs,
      partialTailStartMs,
      progress.upstreamAudioSentMs
    )) {
      hooks.onFrame(frame);
    }
    if (partialCrossesSpeakerBoundary(speaker, partialTailSpeaker)) {
      flush('speaker_change');
    } else if (shouldFlushFinalRun(startMs, endMs, sawFinalToken)) {
      flush('duration_cap');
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
      complete();
    }
  });

  up.on('close', () => {
    if (pumpTimer) clearTimeout(pumpTimer);
    if (!closed) {
      flush('finished');
      closed = true;
      hooks.onClose();
    }
  });
  up.on('error', (err: Error) => {
    if (pumpTimer) clearTimeout(pumpTimer);
    if (!closed) {
      hooks.onFrame({
        t: 'error',
        message: `soniox upstream: ${err.message}`,
        code: 'soniox:upstream_socket_error',
      });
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
 * Build the upstream config from the ticket-bound policy. The default uses
 * Soniox's documented lower-latency semantic endpoint recommendation, with a
 * 1.5 s ceiling; local-first acoustic attribution remains independent of these
 * final boundaries and keeps speaker identity vendor-neutral.
 */
export function sonioxMeetingConfig(endpointing?: SonioxEndpointing) {
  const settings = endpointing ?? DEFAULT_SONIOX_ENDPOINTING;
  return {
    // No api_key: the key goes with the connection (`sonioxUpstreamOptions`).
    // From 15 January 2027 Soniox refuses a connection whose key is only here.
    model: SONIOX_MODEL,
    // Soniox's current realtime API requires the canonical PCM identifier.
    // The legacy `s16le` spelling can yield progress-only responses.
    audio_format: 'pcm_s16le',
    sample_rate: 16000,
    num_channels: 1,
    enable_speaker_diarization: true,
    enable_language_identification: true,
    enable_endpoint_detection: settings.enabled,
    // Soniox rejects every endpoint tuning field while endpoint detection is
    // disabled.  Keep the dashboard policy fully configurable, but only put
    // those fields on the wire for an enabled endpointing session.  Sending
    // them unconditionally made a disabled (and previously default) policy
    // fail after the first PCM packet with no transcript at all.
    ...(settings.enabled
      ? {
          endpoint_latency_adjustment_level: settings.latencyAdjustmentLevel,
          endpoint_sensitivity: settings.sensitivity,
          max_endpoint_delay_ms: settings.maxDelayMs,
        }
      : {}),
  };
}
