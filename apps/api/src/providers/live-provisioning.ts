import { Buffer } from 'node:buffer';
import { type KeyObject, randomUUID } from 'node:crypto';
import { type LiveGrant, SonioxEndpointing } from '@lumen/shared-contracts';
import { z } from 'zod';
import { signPayload, verifyPayload } from '../crypto/signing.js';
import { isAssemblyAiStreamingLanguage } from '../relay/assemblyai-upstream.js';
import { isMetaStreamingLanguage } from '../relay/meta-upstream.js';
import { SpeechmaticsLiveProvisioner } from './registry.js';
import type { SpeechmaticsTokenMinter } from './speechmatics.js';

/**
 * The LUM-0062 live-provisioning seam. `/session/token` resolves the routed
 * vendor, then calls provisionLive(), which dispatches on the vendor registry's
 * `authMode` — NOT on hardcoded vendor branches at the call site. Adding a vendor
 * is a change here + the registry, nothing else.
 *
 *   authMode 'temp-token'  -> mint a short-lived scoped vendor token; the desktop
 *                             connects DIRECT to the vendor WSS.
 *                             (Speechmatics, Soniox, ElevenLabs)
 *   authMode 'server-proxy'-> issue a single-use relay ticket; the desktop connects
 *                             to Lumen's /live-relay and the server holds the key.
 *
 * The vendor master key never reaches the client in either arm.
 */

const RELAY_TICKET_TTL_MS = 30_000;
const MAX_RELAY_TICKET_BYTES = 8_192;
const MAX_RELAY_PAYLOAD_BYTES = 4_096;
const RelayIdentifier = z.string().min(1).max(256).regex(/^\S+$/u);
const RelayClaimsSchema = z.strictObject({
  sub: RelayIdentifier,
  sessionId: RelayIdentifier,
  vendor: z.enum(['soniox', 'assemblyai', 'meta']),
  jti: RelayIdentifier,
  exp: z.number().int().positive(),
  sonioxEndpointing: SonioxEndpointing.unwrap().strict().optional(),
  speakerIdentitySource: z.enum(['local', 'vendor']).optional(),
  language: z
    .string()
    .max(35)
    .regex(/^[a-z]{2,3}(?:-[a-z0-9]{2,8})*$/)
    .optional(),
});
// Matches the prior Speechmatics session-token TTL — long enough to open the WSS
// handshake; the live session continues past it once connected.
const TEMP_TOKEN_TTL_SECONDS = 60;
const ELEVENLABS_TOKEN_TTL_MS = 15 * 60_000;
// `vad_silence_threshold_secs=0.8`: the service finishes a line after 0.8 s of silence
// instead of its 1.5 s default. A line gets its speaker only once it is finished; on the
// public AMI meeting (LUM-0309) that moved a name from a median 16 s after the words to
// 8-9 s, with the same final speaker accuracy and no more word errors (the first name shown
// was right slightly less often: 84.0% against 85.9%). The desktop's own-key URL
// uses the same value (`ELEVENLABS_VAD_SILENCE_SECS` in `transcription/elevenlabs.rs`).
const ELEVENLABS_RT_WSS =
  'wss://api.elevenlabs.io/v1/speech-to-text/realtime?model_id=scribe_v2_realtime&audio_format=pcm_16000&commit_strategy=vad&vad_silence_threshold_secs=0.8&include_language_detection=true&include_timestamps=true';
const SONIOX_TEMP_KEY_URL = 'https://api.soniox.com/v1/auth/temporary-api-key';
const SONIOX_RT_WSS = 'wss://stt-rt.soniox.com/transcribe-websocket';
const SONIOX_TEMP_KEY_TTL_SECONDS = 60;
const SONIOX_SESSION_MAX_SECONDS = 3_600;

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
  sonioxEndpointing?: SonioxEndpointing | undefined;
  speakerIdentitySource?: 'local' | 'vendor' | undefined;
  language?: string | undefined;
}

/** Compact `<base64url(claims)>.<base64url(ed25519 sig)>` ticket. */
export function signRelayTicket(claims: RelayTicketClaims, privateKey: KeyObject): string {
  const payload = Buffer.from(JSON.stringify(claims), 'utf8').toString('base64url');
  const sig = Buffer.from(signPayload(claims, privateKey), 'base64').toString('base64url');
  return `${payload}.${sig}`;
}

function parseRelayClaims(value: unknown): RelayTicketClaims | null {
  const parsed = RelayClaimsSchema.safeParse(value);
  if (!parsed.success) return null;
  const claims = parsed.data;
  if (claims.vendor !== 'soniox' && (!claims.speakerIdentitySource || claims.sonioxEndpointing)) {
    return null;
  }
  if (
    claims.language &&
    ((claims.vendor === 'assemblyai' && !isAssemblyAiStreamingLanguage(claims.language)) ||
      (claims.vendor === 'meta' && !isMetaStreamingLanguage(claims.language)))
  )
    return null;
  return claims;
}

/** Verify the signed policy, bounded encoding and expiry. The relay burns jti. */
export function verifyRelayTicket(ticket: string, publicKey: KeyObject): RelayTicketClaims | null {
  if (ticket.length > MAX_RELAY_TICKET_BYTES) return null;
  const parts = /^([A-Za-z0-9_-]+)\.([A-Za-z0-9_-]{86})$/.exec(ticket);
  if (!parts?.[1] || !parts[2]) return null;
  const payloadB64 = parts[1];
  const sigB64 = parts[2];
  try {
    const payload = Buffer.from(payloadB64, 'base64url');
    const signature = Buffer.from(sigB64, 'base64url');
    if (
      payload.length > MAX_RELAY_PAYLOAD_BYTES ||
      payload.toString('base64url') !== payloadB64 ||
      signature.length !== 64 ||
      signature.toString('base64url') !== sigB64
    )
      return null;
    const raw: unknown = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(payload));
    const claims = parseRelayClaims(raw);
    if (!claims || !verifyPayload(raw, signature.toString('base64'), publicKey)) return null;
    const now = Date.now();
    if (claims.exp <= now || claims.exp > now + RELAY_TICKET_TTL_MS) return null;
    return claims;
  } catch {
    return null;
  }
}

export interface LiveProvisionDeps {
  speechmatics: SpeechmaticsTokenMinter;
  elevenLabsApiKey: string | null;
  sonioxApiKey: string | null;
  assemblyAiApiKey?: string | null;
  metaApiKey?: string | null;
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
  speakerIdentitySource?: 'local' | 'vendor' | undefined;
  language?: string | undefined;
}

export async function provisionLive(
  deps: LiveProvisionDeps,
  ctx: LiveProvisionContext
): Promise<LiveGrant> {
  if (ctx.authMode === 'server-proxy') {
    // Admit only deployed upstreams; the ticket binds one processor and policy.
    if (!['soniox', 'assemblyai', 'meta'].includes(ctx.vendor)) {
      throw new Error(`unsupported_live_vendor:${ctx.vendor}`);
    }
    if (ctx.vendor === 'soniox' && !deps.sonioxApiKey?.trim())
      throw new Error('soniox_unconfigured');
    if (ctx.vendor === 'assemblyai' && !deps.assemblyAiApiKey?.trim())
      throw new Error('assemblyai_unconfigured');
    if (ctx.vendor === 'meta' && !deps.metaApiKey?.trim()) throw new Error('meta_unconfigured');
    const language = ctx.language?.trim().toLowerCase();
    const explicitLanguage = language && language !== 'auto' ? language : undefined;
    if (
      ctx.vendor === 'assemblyai' &&
      explicitLanguage &&
      !isAssemblyAiStreamingLanguage(explicitLanguage)
    )
      throw new Error('assemblyai_unsupported_language');
    if (ctx.vendor === 'meta' && explicitLanguage && !isMetaStreamingLanguage(explicitLanguage))
      throw new Error('meta_unsupported_language');
    const exp = Date.now() + RELAY_TICKET_TTL_MS;
    const claims = parseRelayClaims({
      sub: ctx.userId,
      sessionId: ctx.sessionId,
      vendor: ctx.vendor,
      jti: randomUUID(),
      exp,
      speakerIdentitySource: ctx.speakerIdentitySource ?? 'local',
      ...(explicitLanguage ? { language: explicitLanguage } : {}),
      ...(ctx.vendor === 'soniox' && ctx.sonioxEndpointing
        ? { sonioxEndpointing: ctx.sonioxEndpointing }
        : {}),
    });
    if (!claims) throw new Error('invalid_relay_configuration');
    const ticket = signRelayTicket(claims, deps.signingPrivateKey);
    return {
      mode: 'relay',
      vendor: ctx.vendor,
      relayWssUrl: deps.relayWssBaseUrl,
      relayTicket: ticket,
      expiresAtMs: exp,
    };
  }

  if (ctx.authMode !== 'temp-token') throw new Error('unsupported_live_auth_mode');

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

  if (ctx.vendor === 'soniox') {
    if (!deps.sonioxApiKey) throw new Error('soniox_unconfigured');
    const grant = await mintSonioxTemporaryKey(
      deps.sonioxApiKey,
      ctx.sessionId,
      SONIOX_TEMP_KEY_TTL_SECONDS
    );
    return {
      mode: 'direct',
      vendor: 'soniox',
      token: grant.token,
      wssUrl: SONIOX_RT_WSS,
      expiresAtMs: grant.expiresAtMs,
    };
  }

  if (ctx.vendor === 'speechmatics') {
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

  throw new Error(`unsupported_live_vendor:${ctx.vendor}`);
}

async function mintSonioxTemporaryKey(
  apiKey: string,
  sessionId: string,
  expiresInSeconds: number
): Promise<{ token: string; expiresAtMs: number }> {
  const res = await fetch(SONIOX_TEMP_KEY_URL, {
    method: 'POST',
    headers: {
      authorization: `Bearer ${apiKey}`,
      'content-type': 'application/json',
    },
    body: JSON.stringify({
      usage_type: 'transcribe_websocket',
      expires_in_seconds: expiresInSeconds,
      client_reference_id: sessionId,
      single_use: true,
      max_session_duration_seconds: SONIOX_SESSION_MAX_SECONDS,
    }),
  });
  if (!res.ok) throw new Error(`soniox temporary key mint failed: ${res.status}`);
  const json = (await res.json()) as { api_key?: string; expires_at?: string };
  if (!json.api_key) throw new Error('soniox temporary key mint: missing api_key');
  const parsedExpiry = json.expires_at ? Date.parse(json.expires_at) : Number.NaN;
  return {
    token: json.api_key,
    expiresAtMs: Number.isFinite(parsedExpiry)
      ? parsedExpiry
      : Date.now() + expiresInSeconds * 1_000,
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
