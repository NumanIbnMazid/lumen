import { Buffer } from 'node:buffer';
import { type KeyObject, randomUUID } from 'node:crypto';
import type { LiveGrant, SonioxEndpointing } from '@lumen/shared-contracts';
import { signPayload, verifyPayload } from '../crypto/signing.js';
import { SpeechmaticsLiveProvisioner } from './registry.js';
import type { SpeechmaticsTokenMinter } from './speechmatics.js';

/**
 * The LUM-0062 live-provisioning seam. `/session/token` resolves the routed
 * vendor, then calls provisionLive(), which dispatches on the vendor registry's
 * `authMode` — NOT on hardcoded vendor branches at the call site. Adding a vendor
 * is a change here + the registry, nothing else.
 *
 *   authMode 'temp-token'  -> mint a short-lived scoped vendor token; the desktop
 *                             connects DIRECT to the vendor WSS. (Speechmatics, ElevenLabs)
 *   authMode 'server-proxy'-> issue a single-use relay ticket; the desktop connects
 *                             to Lumen's /live-relay and the server holds the key. (Soniox)
 *
 * The vendor master key never reaches the client in either arm.
 */

const RELAY_TICKET_TTL_MS = 30_000;
// Matches the prior Speechmatics session-token TTL — long enough to open the WSS
// handshake; the live session continues past it once connected.
const TEMP_TOKEN_TTL_SECONDS = 60;
const ELEVENLABS_TOKEN_TTL_MS = 15 * 60_000;
const ELEVENLABS_RT_WSS =
  'wss://api.elevenlabs.io/v1/speech-to-text/realtime?model_id=scribe_v2_realtime&audio_format=pcm_16000&commit_strategy=vad&include_language_detection=true';

export interface RelayTicketClaims {
  /** userId */
  sub: string;
  sessionId: string;
  vendor: string;
  /** single-use id, burned by the relay on first connect */
  jti: string;
  /** epoch ms expiry */
  exp: number;
  /** Signed relay-only endpoint policy; never contains a vendor credential. */
  sonioxEndpointing?: SonioxEndpointing;
}

/** Compact `<base64url(claims)>.<base64url(ed25519 sig)>` ticket. */
export function signRelayTicket(claims: RelayTicketClaims, privateKey: KeyObject): string {
  const payload = Buffer.from(JSON.stringify(claims), 'utf8').toString('base64url');
  const sig = Buffer.from(signPayload(claims, privateKey), 'base64').toString('base64url');
  return `${payload}.${sig}`;
}

/** Verify signature + expiry. Single-use enforcement (jti) is the relay's job. */
export function verifyRelayTicket(ticket: string, publicKey: KeyObject): RelayTicketClaims | null {
  const dot = ticket.indexOf('.');
  if (dot <= 0) return null;
  const payloadB64 = ticket.slice(0, dot);
  const sigB64 = ticket.slice(dot + 1);
  let claims: RelayTicketClaims;
  try {
    claims = JSON.parse(Buffer.from(payloadB64, 'base64url').toString('utf8'));
  } catch {
    return null;
  }
  const sig = Buffer.from(sigB64, 'base64url').toString('base64');
  if (!verifyPayload(claims, sig, publicKey)) return null;
  if (typeof claims.exp !== 'number' || Date.now() > claims.exp) return null;
  return claims;
}

export interface LiveProvisionDeps {
  speechmatics: SpeechmaticsTokenMinter;
  elevenLabsApiKey: string | null;
  relayWssBaseUrl: string;
  signingPrivateKey: KeyObject;
}

export interface LiveProvisionContext {
  vendor: string;
  authMode: string;
  region: string;
  userId: string;
  sessionId: string;
  sonioxEndpointing?: SonioxEndpointing;
}

export async function provisionLive(
  deps: LiveProvisionDeps,
  ctx: LiveProvisionContext
): Promise<LiveGrant> {
  if (ctx.authMode === 'server-proxy') {
    const exp = Date.now() + RELAY_TICKET_TTL_MS;
    const ticket = signRelayTicket(
      {
        sub: ctx.userId,
        sessionId: ctx.sessionId,
        vendor: ctx.vendor,
        jti: randomUUID(),
        exp,
        ...(ctx.sonioxEndpointing ? { sonioxEndpointing: ctx.sonioxEndpointing } : {}),
      },
      deps.signingPrivateKey
    );
    return {
      mode: 'relay',
      vendor: ctx.vendor,
      relayWssUrl: deps.relayWssBaseUrl,
      relayTicket: ticket,
      expiresAtMs: exp,
    };
  }

  // temp-token vendors — connect direct with a short-lived scoped token.
  if (ctx.vendor === 'elevenlabs') {
    if (!deps.elevenLabsApiKey) throw new Error('elevenlabs_unconfigured');
    const token = await mintElevenLabsToken(deps.elevenLabsApiKey);
    return {
      mode: 'direct',
      vendor: 'elevenlabs',
      token,
      wssUrl: ELEVENLABS_RT_WSS,
      expiresAtMs: Date.now() + ELEVENLABS_TOKEN_TTL_MS,
    };
  }

  // Default temp-token vendor: Speechmatics (preserves the existing working path).
  const grant = await new SpeechmaticsLiveProvisioner(deps.speechmatics).provisionLiveAccess({
    region: ctx.region,
    ttlSeconds: TEMP_TOKEN_TTL_SECONDS,
    context: { userId: ctx.userId },
  });
  return {
    mode: 'direct',
    vendor: 'speechmatics',
    token: grant.token,
    wssUrl: grant.wssUrl ?? '',
    expiresAtMs: grant.expiresAtMs,
  };
}

/** ElevenLabs single-use realtime token (15-min, one-shot). Key stays server-side. */
async function mintElevenLabsToken(apiKey: string): Promise<string> {
  const res = await fetch('https://api.elevenlabs.io/v1/single-use-token/realtime_scribe', {
    method: 'POST',
    headers: { 'xi-api-key': apiKey },
  });
  if (!res.ok) throw new Error(`elevenlabs token mint failed: ${res.status}`);
  const json = (await res.json()) as { token?: string };
  if (!json.token) throw new Error('elevenlabs token mint: missing token');
  return json.token;
}
