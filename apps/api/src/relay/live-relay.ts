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
  | { t: 'partial'; text: string; speaker?: string; language?: string }
  | {
      t: 'final';
      text: string;
      speaker?: string;
      language?: string;
      startMs: number;
      endMs: number;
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
    if (isBinary) upstream.pushPcm(data);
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

/**
 * Soniox upstream: holds the key, streams PCM, and does the vendor-specific
 * segmentation (accumulate final tokens; flush on `<end>`, speaker change, or a
 * long-enough already-final run) so the desktop receives clean partial/final frames.
 */
// Cap pre-open buffering at ~10s of 20ms frames so a slow/failed upstream open
// can't grow per-connection memory unbounded; drop-oldest keeps us near-live.
const MAX_PENDING_FRAMES = 500;

function openSonioxUpstream(apiKey: string, hooks: RelayUpstreamHooks): RelayUpstream {
  const up = new WebSocket(SONIOX_WS_URL);
  const pending: Buffer[] = [];
  let ready = false;
  let closed = false;

  // in-flight segment
  let text = '';
  let startMs: number | null = null;
  let endMs: number | null = null;
  let speaker: string | undefined;
  let language: string | undefined;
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
      ...(speaker ? { speaker } : {}),
      ...(language ? { language } : {}),
    });
    text = '';
    startMs = endMs = null;
  };

  up.on('open', () => {
    ready = true;
    up.send(
      JSON.stringify({
        api_key: apiKey,
        model: SONIOX_MODEL,
        audio_format: 's16le',
        sample_rate: 16000,
        num_channels: 1,
        enable_speaker_diarization: true,
        enable_language_identification: true,
        enable_endpoint_detection: true,
      })
    );
    for (const buf of pending) up.send(buf);
    pending.length = 0;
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
      error_code?: number | null;
      error_message?: string | null;
    };
    try {
      msg = JSON.parse(raw.toString('utf8'));
    } catch {
      return;
    }
    if (msg.error_code != null) {
      hooks.onFrame({
        t: 'error',
        message: `soniox ${msg.error_code}: ${msg.error_message ?? ''}`,
      });
      return;
    }
    let partialTail = '';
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
      }
    }
    if (shouldFlushFinalRun(startMs, endMs, sawFinalToken)) {
      flush();
    }
    const partial = `${text}${partialTail}`.trim();
    if (partial.length > 0) {
      hooks.onFrame({
        t: 'partial',
        text: partial,
        ...(speaker ? { speaker } : {}),
        ...(language ? { language } : {}),
      });
    }
    if (msg.finished) flush();
  });

  up.on('close', () => {
    if (!closed) {
      flush();
      closed = true;
      hooks.onClose();
    }
  });
  up.on('error', (err: Error) => {
    if (!closed) {
      hooks.onFrame({ t: 'error', message: `soniox upstream: ${err.message}` });
      closed = true;
      hooks.onClose();
    }
  });

  return {
    pushPcm(frame: Buffer) {
      if (closed) return;
      if (ready && up.readyState === WebSocket.OPEN) {
        up.send(frame);
      } else {
        pending.push(frame);
        if (pending.length > MAX_PENDING_FRAMES) pending.shift();
      }
    },
    close() {
      closed = true;
      try {
        if (up.readyState === WebSocket.OPEN) up.send('');
        up.close();
      } catch {
        /* ignore */
      }
    },
  };
}
