/**
 * Runtime configuration. Secrets (vendor keys, signing private key, Paddle
 * webhook secret) are read from the environment only — never from client input,
 * never logged, never persisted to the database in plaintext.
 */

export interface ApiEnv {
  port: number;
  /** Ed25519 private key (PEM) used to sign entitlement/config snapshots. */
  signingPrivateKeyPem: string | null;
  signingKeyId: string;
  /** Offline grace window for signed snapshots, in milliseconds. */
  snapshotTtlMs: number;
  /** Speechmatics management API key (mints short-lived realtime tokens). */
  speechmaticsApiKey: string | null;
  /** AssemblyAI key used to proxy recap + chat. */
  assemblyAiApiKey: string | null;
  /** Paddle webhook signing secret for signature verification. */
  paddleWebhookSecret: string | null;
  /** Supabase project URL + JWKS for verifying user access tokens. */
  supabaseJwksUrl: string | null;
  supabaseJwtIssuer: string | null;
}

function int(value: string | undefined, fallback: number): number {
  const n = value ? Number.parseInt(value, 10) : Number.NaN;
  return Number.isFinite(n) ? n : fallback;
}

const DAY_MS = 86_400_000;

export function loadEnv(source: NodeJS.ProcessEnv = process.env): ApiEnv {
  return {
    port: int(source.PORT, 8787),
    signingPrivateKeyPem: source.LUMEN_SIGNING_PRIVATE_KEY ?? null,
    signingKeyId: source.LUMEN_SIGNING_KEY_ID ?? 'dev',
    snapshotTtlMs: int(source.LUMEN_SNAPSHOT_TTL_MS, 7 * DAY_MS),
    speechmaticsApiKey: source.LUMEN_SPEECHMATICS_API_KEY ?? null,
    assemblyAiApiKey: source.LUMEN_ASSEMBLYAI_API_KEY ?? null,
    paddleWebhookSecret: source.LUMEN_PADDLE_WEBHOOK_SECRET ?? null,
    supabaseJwksUrl: source.LUMEN_SUPABASE_JWKS_URL ?? null,
    supabaseJwtIssuer: source.LUMEN_SUPABASE_JWT_ISSUER ?? null,
  };
}
