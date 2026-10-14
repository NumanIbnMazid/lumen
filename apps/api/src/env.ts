/**
 * Runtime configuration. Secrets (vendor keys, signing private key, Paddle
 * webhook secret) are read from the environment only — never from client input,
 * never logged, never persisted to the database in plaintext.
 */

export interface ApiEnv {
  port: number;
  /** Postgres connection string for the control plane (optional — in-memory when absent). */
  databaseUrl: string | null;
  /** Ed25519 private key (PEM) used to sign entitlement/config snapshots. */
  signingPrivateKeyPem: string | null;
  signingKeyId: string;
  /** Offline grace window for signed snapshots, in milliseconds. */
  snapshotTtlMs: number;
  /** Speechmatics management API key (mints short-lived realtime tokens). */
  speechmaticsApiKey: string | null;
  /** Speechmatics API region for usage reporting (default eu1). */
  speechmaticsRegion: string;
  /**
   * Opt-in for server-side language auto-detection on `auto` batch requests
   * (LUM-0051). OFF by default because the Speechmatics LID adapter runs a full
   * transcription job to detect, so enabling it double-transcribes an `auto` request
   * (LID job + the main transcription) — a real per-request cost the operator must
   * accept. Needs a Speechmatics key to have any effect.
   */
  languageDetectEnabled: boolean;
  /** ElevenLabs key — mints single-use realtime tokens (temp-token vendor). */
  elevenLabsApiKey: string | null;
  /** Soniox master key — SERVER ONLY; mints scoped temporary keys and backs the relay fallback. */
  sonioxApiKey: string | null;
  /** Public base WSS URL the desktop uses to reach Lumen's audio relay. */
  relayWssBaseUrl: string;
  /** AssemblyAI key used for managed live speech, recap and chat. */
  assemblyAiApiKey: string | null;
  /** Meta Muse master key; used only by the server relay. */
  metaApiKey?: string | null;
  /** Paddle webhook signing secret for signature verification. */
  paddleWebhookSecret: string | null;
  /** Paddle server API key for portal sessions and payment methods (secret). */
  paddleApiKey: string | null;
  /** Paddle client-side token for checkout overlay (public, safe for landing). */
  paddleClientToken: string | null;
  paddleEnvironment: 'sandbox' | 'production';
  /** Map plan revision id → Paddle price id (JSON object in env). */
  paddlePriceByRevision: Record<string, string>;
  /** Supabase project URL + JWKS for verifying user access tokens. */
  supabaseJwksUrl: string | null;
  supabaseJwtIssuer: string | null;
  /** Allowed CORS origins for browser clients (dashboard, landing). */
  corsOrigins: string[];
  /** Paste into Paddle → Checkout → Default payment link. */
  checkoutDefaultUrl: string;
}

function int(value: string | undefined, fallback: number): number {
  const n = value ? Number.parseInt(value, 10) : Number.NaN;
  return Number.isFinite(n) ? n : fallback;
}

const DAY_MS = 86_400_000;

function parseJsonRecord(raw: string | undefined): Record<string, string> {
  if (!raw) return {};
  try {
    const parsed = JSON.parse(raw) as Record<string, string>;
    return parsed && typeof parsed === 'object' ? parsed : {};
  } catch {
    return {};
  }
}

export function loadEnv(source: NodeJS.ProcessEnv = process.env): ApiEnv {
  const paddleClientToken = source.LUMEN_PADDLE_CLIENT_TOKEN?.trim() || null;
  let paddleEnvironment: 'sandbox' | 'production' =
    source.LUMEN_PADDLE_ENV === 'production' ? 'production' : 'sandbox';
  if (paddleClientToken?.startsWith('live_')) paddleEnvironment = 'production';
  if (paddleClientToken?.startsWith('test_')) paddleEnvironment = 'sandbox';
  const corsRaw =
    source.LUMEN_CORS_ORIGINS ??
    'http://127.0.0.1:1440,http://localhost:1440,http://127.0.0.1:1450,http://localhost:1450';
  const checkoutDefaultUrl =
    source.LUMEN_CHECKOUT_DEFAULT_URL?.trim() || 'http://127.0.0.1:1450/checkout?plan=starter';
  return {
    port: int(source.PORT, 8787),
    databaseUrl: source.DATABASE_URL ?? source.LUMEN_DATABASE_URL ?? null,
    signingPrivateKeyPem: source.LUMEN_SIGNING_PRIVATE_KEY ?? null,
    signingKeyId: source.LUMEN_SIGNING_KEY_ID ?? 'dev',
    snapshotTtlMs: int(source.LUMEN_SNAPSHOT_TTL_MS, 7 * DAY_MS),
    speechmaticsApiKey: source.LUMEN_SPEECHMATICS_API_KEY ?? null,
    speechmaticsRegion: source.LUMEN_SPEECHMATICS_REGION ?? 'eu1',
    languageDetectEnabled:
      source.LUMEN_LANGUAGE_DETECT === '1' || source.LUMEN_LANGUAGE_DETECT === 'true',
    elevenLabsApiKey: source.LUMEN_ELEVENLABS_API_KEY ?? null,
    sonioxApiKey: source.LUMEN_SONIOX_API_KEY?.trim() || null,
    relayWssBaseUrl: source.LUMEN_RELAY_WSS_URL?.trim() || 'ws://127.0.0.1:8787/live-relay',
    assemblyAiApiKey: source.LUMEN_ASSEMBLYAI_API_KEY ?? null,
    metaApiKey: source.LUMEN_META_API_KEY?.trim() || null,
    paddleWebhookSecret: source.LUMEN_PADDLE_WEBHOOK_SECRET ?? null,
    paddleApiKey: source.LUMEN_PADDLE_API_KEY?.trim() || null,
    paddleClientToken,
    paddleEnvironment,
    paddlePriceByRevision: parseJsonRecord(source.LUMEN_PADDLE_PRICES_JSON),
    supabaseJwksUrl: source.LUMEN_SUPABASE_JWKS_URL ?? null,
    supabaseJwtIssuer: source.LUMEN_SUPABASE_JWT_ISSUER ?? null,
    corsOrigins: corsRaw
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean),
    checkoutDefaultUrl,
  };
}
